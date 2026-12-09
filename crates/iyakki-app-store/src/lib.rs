//! STORE as an SDK app (migration of the native tile to the UI SDK, owner decision 2026-11-26): DISCOVER, INSTALLED and SETTINGS, as a `UiApp` over a [`StorePort`]. It does
//! what those pages of the Store tile (`iyakki-tile-store`) do; Publishers and Setup are the rows F-SDK-1082 (the rest) and F-SDK-1083. Three tabs (a tap, or Tab) switch
//! between the pages. **Installed** (`installed.rs`): what is installed by type, how each stands, update (after a card that lists what it changes), Update all, go back a
//! version, pin, turn off and on, remove (a Material dialog with the removal plan; deleting its data needs its name typed). **Settings** (`settings.rs`): the catalogs
//! (add by address or folder, switch, remove), the catalog switch, the daily check, a licence from a file, trusted publisher keys; only administrators change them.
//!
//! * The catalogs' items as cards (title, who vouches, publisher, kind and summary, state and price) in one list with a search field: type to narrow it, Up and Down
//!   choose, Enter or a tap opens the details; three chips (price, kind, trust) and a store picker narrow it further; "Check for news" looks at the catalogs again.
//! * The details of an item: what the catalog says it can do, what is new, the licence, the size, the catalog; buttons Install (or Update), Remove.
//! * **Nothing is installed without the review.** Install reads the package through the port and shows who vouches for it, the checks, what it asks for and every warning;
//!   only then does "Install" ask the port to install exactly that item. A refusal (a paid app without a licence, a made-up example, a catalog that expired) is shown in
//!   words and no install button is offered. Remove is asked first, in a Material dialog.
//! * The app reads no catalog, downloads no package and writes no installed list itself: all of it is the port's.
//!
//! Keys: in the list, type to search, Up / Down / PageUp / PageDown / Home / End choose, Enter opens, Esc clears the search and then leaves; on the details `i` installs (`u`
//! updates), `r` removes, Esc goes back; on the review `y` or Enter installs, `n` or Esc cancels. Every colour is the Look's, every size the skin's; the list and the
//! pages scroll by wheel, trackpad, a finger and keys.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Gesture, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent, DialogSize};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::scrollarea::{ScrollArea, View as PageView};
use iyakki_ui_sdk::setup::{SetupCluster, SetupDetails, SetupHardware, SetupPage, SetupPlan, SetupPort, SetupRemoval, SetupServices};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::store::{CatalogItem, DataSnapshot, DriversInfo, InstalledItem, JobStatus, MemStore, PublisherRow, ReviewCard, Standing, StoreJob, StoreOrg, StorePort, StoreProbe, StoreSettings, Trust, UpdateCard, TYPE_LABELS};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod chat_tools;
mod drivers;
mod installed;
mod jobs;
mod org;
mod publishers;
mod settings;
mod setup;
mod snapshots;

pub use setup::{SetupFilter, SetupTab, MAX_SETUP_CARDS};

pub use chat_tools::tool_specs;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "store";

/// The colour of the tile: the Look's accent pair's lime-like accent (the older tile's yellow-green), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.accent
}

pub const HINT: &str = "type to search · ↑↓ choose · Enter details · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 10] = [
    "STORE is where skills, tools, servers, themes and apps come from. Discover lists what your catalogs offer under Featured, New and All apps (a tap on a heading folds it). Type to search; the chips narrow the list by price, kind, trust, category and publisher; Store picks one catalog and is remembered.",
    "Enter or a tap opens the details: what the catalog says it can do, what is new, the licence, the size and the catalog it came from. Rename, Tags and Group give an item a title, tags and a group of your own (only you see them); your star rating and comment stay on this computer.",
    "Install reads the package and shows you who vouches for it, the checks, everything it asks for and every warning. Nothing is installed until you press Install on that review; Cancel (n) leaves everything as it was. Reading a catalog or a package runs on the side with a progress line and a Cancel.",
    "Remove asks first. A paid app stays locked until its licence is added; Buy opens the seller's own page in the browser and IYAKKI never sees the payment. A made-up example can never be installed.",
    "Installed lists what you have by type with how each stands. Chips: Type (Drivers shows the drivers for this machine), Updates, Tag, View (flat, My groups, category, type, catalog), New group and Manage groups. Open one to update it (you see what changes first), go back a version, pin it, turn it off, open it or remove it. Update all asks first.",
    "Publishers lists who the apps come from; a tap shows their apps on Discover.",
    "Settings lists your catalogs and lets an administrator add, switch and remove them, show or hide Discover, turn the daily check on, publish to a private store, find USB sticks, add a licence and trust a publisher key. A store added by address is read first: you compare its key's fingerprint with the one its owner gave you before it is added.",
    "Install from a file reads a package (.iyp) and shows its review first, like anything from a catalog.",
    "The Drivers chip lists drivers for this machine: install from the catalog, from a folder or stick, or the camera firmware from the manufacturer's file (after you accept its licence), through the same review.",
    "Setup (a page only where this computer has one) lists the system's building blocks as cards: one button each, and a plan with the steps in order and their sizes before anything is installed. A firmware pack asks for the vendor's licence first. Hardware shows graphics, camera and firmware; Services starts and stops the managed k3s node. Only administrators change the machine.",
];

// ---- action numbers (a hit region's action)
const A_BACK: u32 = 1;
const A_REFRESH: u32 = 2;
const A_PRICE: u32 = 3;
const A_KIND: u32 = 4;
const A_TRUST: u32 = 5;
const A_STORE: u32 = 6;
const A_INSTALL: u32 = 7;
const A_REMOVE: u32 = 8;
const A_CANCEL: u32 = 9;
const A_DISMISS: u32 = 10;
const A_ROW_INSTALL: u32 = 12;
const A_ROW_UPDATE: u32 = 14;
const A_ROW_REMOVE: u32 = 15;
const A_CONFIRM: u32 = 13;
const A_UPDATE: u32 = 30;
const A_TOGGLE: u32 = 31;
const A_PIN: u32 = 32;
const A_ROLLBACK: u32 = 33;
const A_UPDATE_ALL: u32 = 34;
const A_ITYPE: u32 = 35;
const A_ADD_URL: u32 = 36;
const A_ADD_FOLDER: u32 = 37;
const A_SHOW: u32 = 38;
const A_DAILY: u32 = 39;
const A_LICENCE: u32 = 40;
const A_TRUST_KEY: u32 = 41;
const A_BUY: u32 = 42;
const A_CATEGORY: u32 = 43;
const A_PUBLISHER: u32 = 44;
const A_JOB_CANCEL: u32 = 45;
const A_IUPDATES: u32 = 46;
const A_ITAG: u32 = 47;
const A_IVIEW: u32 = 48;
const A_NEW_GROUP: u32 = 49;
const A_MANAGE_GROUPS: u32 = 50;
const A_RENAME: u32 = 51;
const A_TAGS: u32 = 52;
const A_MOVE: u32 = 53;
const A_OPEN_APP: u32 = 54;
const A_PIN_PROBE: u32 = 55;
const A_OFFICIAL: u32 = 56;
const A_STICKS: u32 = 57;
const A_FROM_FILE: u32 = 58;
const A_LICENCE_WAITING: u32 = 60;
const A_DEPLOY: u32 = 61;
const A_REPAIR: u32 = 62;
const A_DRV_INSTALL: u32 = 63;
const A_DRV_REMOVE: u32 = 64;
const A_RATE_COMMENT: u32 = 65;
const A_RATE_FORGET: u32 = 66;
const A_RESTORE: u32 = 67;
/// A star of the rating (`+ n`, 1 to 5).
const A_STAR: u32 = 70;
/// Setup: the sub-page strip (it uses `tabs::ACTIONS` numbers), the install-all and k3s buttons, a section's button (`+ i`) and a card's (`+ i`).
const A_SETUP_TABS: u32 = 200;
const A_SETUP_ALL: u32 = 2120;
const A_SETUP_K3S_START: u32 = 2121;
const A_SETUP_K3S_STOP: u32 = 2122;
const A_SETUP_RESTART: u32 = 2123;
const A_SETUP_DELCAM: u32 = 2124;
const A_SETUP_SECTION: u32 = 2100;
const A_SETUP_CARD: u32 = 2000;
/// A card's Remove button (`+ i`), and the two choices of the removal review.
const A_SETUP_REMOVE: u32 = 2200;
const A_RM_DATA: u32 = 2290;
/// A card's extra buttons (`+ card * 4 + i`).
const A_SETUP_EXTRA: u32 = 2300;
/// A card's Details button (`+ i`).
const A_SETUP_DETAIL: u32 = 2600;
const A_SETUP_CLUSTER: u32 = 2670;
const A_SETUP_USE_CLUSTER: u32 = 2700;
const A_SETUP_MANAGE_CLUSTERS: u32 = 2699;
const EXTRAS_PER_CARD: usize = 4;
/// Setup: search, the Show chip, the section chip, Clear, and Show all AI tools.
/// The live search field of Setup (a `MultiLine` uses 4 numbers from here).
const A_SETUP_BOX: u32 = 2140;
const A_SETUP_FILTER: u32 = 2131;
const A_SETUP_CAT: u32 = 2132;
const A_SETUP_CLEAR: u32 = 2133;
const A_SETUP_ALLAI: u32 = 2134;
const A_RM_DEPS: u32 = 2291;
/// The group manager's rows: rename, colour, fold and delete (`+ i`, one per group).
const A_GRP_RENAME: u32 = 400;
const A_GRP_COLOUR: u32 = 440;
const A_GRP_FOLD: u32 = 480;
const A_GRP_DELETE: u32 = 520;
/// Settings: the "publish here" button of a catalog row (`+ i`).
const A_SRC_PUBLISH: u32 = 340;
/// Settings: the catalog rows' buttons (`+ i`, at most 8 catalogs).
const A_SRC_TOGGLE: u32 = 300;
const A_SRC_REMOVE: u32 = 320;
const MAX_SOURCES: usize = 8;
const A_SCROLL: u32 = 120;
const A_DIALOG: u32 = 140;
/// The install review's dialog (F-SDK-9911): its buttons and scroll area take the ids from here up.
const A_REVIEW: u32 = 3000;
const A_TABS: u32 = 160;
const A_FORM: u32 = 1400;
/// The installed list's actions.
const A_INST_LIST: u32 = 1200;
/// The Publishers and Drivers lists' actions.
const A_PUB_LIST: u32 = 1600;
const A_DRV_LIST: u32 = 1800;
/// The list's actions run from here (a list uses `iyakki_ui_sdk::listview::ACTIONS` numbers).
const A_LIST: u32 = 1000;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The most lines of a message under the title.
const MESSAGE_LINES: usize = 3;
/// How often the catalogs are read again (the chat may have installed something), in the host's milliseconds.
const REFRESH_MS: u64 = 4000;
/// Cards the list keeps room for before the chips are left out of a pane that is too short.
const MIN_LIST_CARDS: f32 = 3.0;
/// The kinds the chip steps through (the older tile's order).
const KINDS: [&str; 5] = ["skill", "tool", "mcp", "cli", "theme"];
/// The most categories the chip steps through.
const MAX_CATEGORIES: usize = 8;
/// The most lines of the preview a review shows, and of each line.
const PREVIEW_LINES: usize = 8;

/// The words of a kind.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "skill" => "Skill",
        "tool" => "Tool",
        "mcp" => "MCP server",
        "cli" => "Command-line tool",
        "agent" => "Agent preset",
        "template" => "Template",
        "theme" => "Theme",
        "app" => "App",
        _ => "Other",
    }
}

/// A size in words ("12 KB", "1.5 MB"); empty for none.
pub fn size_text(n: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * KB;
    if n >= MB {
        format!("{:.1} MB", n as f64 / MB as f64)
    } else if n >= KB {
        format!("{} KB", n.div_ceil(KB))
    } else if n > 0 {
        format!("{n} B")
    } else {
        String::new()
    }
}

/// The price chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Price {
    All,
    Free,
    Paid,
}

/// The three pages the tabs switch between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Discover,
    Installed,
    Publishers,
    Settings,
    /// The system's building blocks, hardware and services; there only when the port has a Setup.
    Setup,
}

impl Section {
    pub const ALL: [Section; 4] = [Section::Discover, Section::Installed, Section::Publishers, Section::Settings];
    /// The pages when the port has a Setup.
    pub const WITH_SETUP: [Section; 5] = [Section::Discover, Section::Installed, Section::Publishers, Section::Settings, Section::Setup];

    pub fn label(self) -> &'static str {
        match self {
            Section::Discover => "Discover",
            Section::Installed => "Installed",
            Section::Publishers => "Publishers",
            Section::Settings => "Settings",
            Section::Setup => "Setup",
        }
    }
}

/// What the page shows.
#[derive(Clone, Debug)]
pub enum View {
    /// The top of the chosen [`Section`].
    Browse,
    /// An installed item, by its key.
    InstalledItem(String),
    /// What an update changes, before it is applied (the installed item's key is in the card).
    Update(Box<UpdateCard>),
    /// The details of the item `kind:name`.
    Detail(String),
    /// The review of an install; whether it was opened from the details (Cancel goes back there).
    Review(Box<ReviewCard>, bool),
    /// What a store added by address says about itself and its key's fingerprint, before it is added (the name the person typed with it).
    Probe(Box<StoreProbe>, String),
    /// The person's groups: rename, colour, fold and delete each.
    Groups,
    /// A driver pack of the Drivers page, by its id.
    Driver(String),
    /// What an install from the Setup page would run, before it starts.
    SetupPlan(Box<SetupPlan>),
    /// What removing a Setup item does, before it is removed.
    SetupRemove(Box<SetupRemoval>),
    /// The facts and technical details of a Setup card.
    SetupDetails(Box<SetupDetails>),
    /// The clusters of the person with the one in use marked (F-SDK-3404).
    SetupClusters(Vec<SetupCluster>),
}

/// What the dialog asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    /// Remove a catalog item (Discover).
    Remove { kind: String, name: String },
    /// Remove an installed item after its plan; with data the dialog has three buttons.
    RemoveInstalled { key: String, has_data: bool },
    UpdateAll,
    Rollback { key: String },
    /// Put an item's data back from one of its copies.
    RestoreData { key: String, snapshot: String },
    RemoveCatalog { id: String },
    RemoveDriver { id: String },
    DeleteGroup { id: String },
    /// Restart the machine to finish a firmware install.
    Restart,
    /// Delete the data of a Setup item with it (the last question).
    SetupRemoveData { id: String, with_deps: bool },
    /// Make a cluster the one the installs go to.
    SetupCluster { id: String, name: String },
}

/// What a form is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FormFor {
    AddCatalog { folder: bool },
    Licence,
    TrustKey,
    /// Type the item's name to delete its data with it.
    DeleteData { key: String },
    /// An item's own title.
    Title { key: String },
    /// An item's tags.
    Tags { key: String },
    NewGroup,
    RenameGroup { id: String },
    /// Choose the group of an item.
    MoveItem { key: String },
    /// A package file to install.
    InstallFile,
    /// The folder a driver pack is made from.
    DriverFolder { id: String },
    /// The manufacturer's driver file and the licence answer.
    DriverFile { id: String },
    /// The comment of the person's own rating.
    Comment { key: String },
    /// The words the Setup cards are narrowed by.
    /// Which copy of an item's data to put back.
    RestoreData { key: String },
    /// The vendor's licence of a firmware pack, and where the files come from.
    SetupLicence { id: String, folder_ok: bool, routes: Vec<String>, option: bool },
}

/// A button of a page: its words, action, whether it is the main one, whether it destroys, and its key.
struct Btn {
    label: String,
    action: u32,
    primary: bool,
    danger: bool,
    key: Option<&'static str>,
}

/// The one-line search field of Setup, Software (`/` or a tap puts the cursor in it).
fn search_box() -> MultiLine {
    let mut b = MultiLine::new(A_SETUP_BOX, "Search the cards");
    b.enter = EnterMode::Send;
    b.min_rows = 1;
    b.max_rows = 1;
    b.set_max(iyakki_ui_sdk::listview::MAX_FILTER);
    b.placeholder = "Type to narrow: a name, what it does, a section".into();
    b
}

fn btn(label: &str, action: u32, primary: bool, key: Option<&'static str>) -> Btn {
    Btn { label: label.into(), action, primary, danger: false, key }
}

pub struct StoreApp {
    port: Box<dyn StorePort>,
    on: bool,
    stores: Vec<(String, String)>,
    store_pick: String,
    items: Vec<CatalogItem>,
    price: Price,
    kind: Option<usize>,
    trust: Option<Trust>,
    list: ListView,
    view: View,
    msg: Option<(String, bool)>,
    dlg: Option<Dialog>,
    /// F-SDK-811b: the question card after its answer, drawn until its exit is over; `now` is the host clock of the last event or frame.
    fading: Option<Dialog>,
    now: u64,
    /// F-SDK-9911: the install review's dialog (made when the review opens, dropped when it closes); `view` stays `View::Review` so the chat tools and the port work as before.
    review_dlg: Option<Dialog>,
    confirm: Option<Ask>,
    scroll: ScrollArea,
    last_ms: Option<u64>,
    section: Section,
    tabs: TabStrip,
    inst: Vec<InstalledItem>,
    /// The copies of the open item's data, newest first.
    snaps: Vec<DataSnapshot>,
    inst_list: ListView,
    inst_type: Option<usize>,
    settings: StoreSettings,
    form: Option<(FormFor, ModalForm)>,
    /// The person's own arrangement (titles, tags, groups), read with every load.
    org: StoreOrg,
    /// Headings folded in Discover and in the plain groupings of Installed (the person's own groups fold in the arrangement).
    folded: std::collections::BTreeSet<String>,
    /// The Installed list shows only what has an update.
    inst_updates: bool,
    /// The Installed list shows only this tag.
    inst_tag: Option<String>,
    category: Option<String>,
    publisher_pick: Option<String>,
    publishers: Vec<PublisherRow>,
    pub_list: ListView,
    drivers: DriversInfo,
    drv_list: ListView,
    /// The job running off the drawing thread, and what it said last.
    running: Option<jobs::Running>,
    job_line: Option<JobStatus>,
    /// The name typed with an address a key check was started for.
    probe_name: String,
    /// A request for the shell: `(app id, item)`.
    request: Option<(String, String)>,
    /// The person's own rating of the item whose page is open.
    rating: Option<iyakki_ui_sdk::store::Rating>,
    /// The pages the tabs switch between (Setup only when the port has one).
    sections: Vec<Section>,
    /// The Setup page's port, and what its three pages last showed.
    setup: Option<Box<dyn SetupPort>>,
    setup_page: SetupPage,
    setup_hw: SetupHardware,
    setup_svc: SetupServices,
    setup_tab: SetupTab,
    setup_tabs: iyakki_ui_sdk::tabs::TabStrip,
    /// The two choices of the removal review: delete the data too, remove what needs it first.
    setup_rm: (bool, bool),
    /// What the Software page is narrowed to: the words typed, the Show chip, the section chip (a section id).
    setup_query: String,
    /// The finger drag that just ended was the Installed list's scroll: the drop the host reports for it is not a move.
    scrolled_by_drag: bool,
    /// The live search field above the cards of Setup, Software (one line; what is typed is `setup_query`).
    setup_box: MultiLine,
    setup_filter: setup::SetupFilter,
    setup_cat: Option<String>,
    /// When the page was last read while something installed.
    setup_beat: Option<u64>,
}

impl StoreApp {
    /// The app over a port; the catalogs are read once now.
    pub fn new(port: Box<dyn StorePort>) -> StoreApp {
        let mut list = ListView::new(A_LIST, Select::Single);
        list.style = ListStyle::Cards;
        list.search_label = "Search the store".into();
        // one button: two do not fit a phone-width card at the largest text size (the card itself opens the details)
        list.row_buttons = vec![("Install".into(), A_ROW_INSTALL)];
        let mut inst_list = ListView::new(A_INST_LIST, Select::Single);
        inst_list.style = ListStyle::Cards;
        inst_list.search_label = "Search what is installed".into();
        let mut pub_list = ListView::new(A_PUB_LIST, Select::Single);
        pub_list.style = ListStyle::Cards;
        pub_list.search_label = "Search publishers".into();
        let mut drv_list = ListView::new(A_DRV_LIST, Select::Single);
        drv_list.style = ListStyle::Cards;
        drv_list.search_label = "Search drivers".into();
        let mut port = port;
        let store_pick = port.store_choice();
        let setup = port.setup();
        let sections: Vec<Section> = if setup.is_some() { Section::WITH_SETUP.to_vec() } else { Section::ALL.to_vec() };
        let labels: Vec<&str> = sections.iter().map(|s| s.label()).collect();
        let mut a = StoreApp {
            port,
            on: true,
            stores: Vec::new(),
            store_pick,
            items: Vec::new(),
            price: Price::All,
            kind: None,
            trust: None,
            list,
            view: View::Browse,
            msg: None,
            dlg: None,
            fading: None,
            now: 0,
            review_dlg: None,
            confirm: None,
            scroll: ScrollArea::new(A_SCROLL),
            last_ms: None,
            section: Section::Discover,
            tabs: TabStrip::segmented(A_TABS, &labels),
            inst: Vec::new(),
            snaps: Vec::new(),
            inst_list,
            inst_type: None,
            settings: StoreSettings::default(),
            form: None,
            org: StoreOrg::default(),
            folded: Default::default(),
            inst_updates: false,
            inst_tag: None,
            category: None,
            publisher_pick: None,
            publishers: Vec::new(),
            pub_list,
            drivers: DriversInfo::default(),
            drv_list,
            running: None,
            job_line: None,
            probe_name: String::new(),
            request: None,
            rating: None,
            sections,
            setup,
            setup_page: SetupPage::default(),
            setup_hw: SetupHardware::default(),
            setup_svc: SetupServices::default(),
            setup_tab: SetupTab::Software,
            setup_tabs: setup::setup_tabs(),
            setup_rm: (false, false),
            setup_query: String::new(),
            scrolled_by_drag: false,
            setup_box: search_box(),
            setup_filter: setup::SetupFilter::All,
            setup_cat: None,
            setup_beat: None,
        };
        a.load();
        a
    }

    /// An app over the in-memory port with nothing in it: what a host shows before it has the core.
    pub fn empty() -> StoreApp {
        StoreApp::new(Box::new(MemStore::empty()))
    }

    // ---- what a test reads
    pub fn view_state(&self) -> &View {
        &self.view
    }
    /// True while the install review is on the screen as a dialog (F-SDK-9911).
    pub fn review_dialog_open(&self) -> bool {
        matches!(self.view, View::Review(..))
    }
    pub fn items(&self) -> &[CatalogItem] {
        &self.items
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn asking_to_remove(&self) -> bool {
        self.confirm.is_some()
    }
    pub fn section(&self) -> Section {
        self.section
    }
    /// The installed items the port gave last.
    pub fn installed(&self) -> &[InstalledItem] {
        &self.inst
    }
    /// The ids of the installed cards the list shows now, top first.
    pub fn installed_shown(&self) -> Vec<String> {
        let all = self.inst_list.items();
        self.inst_list.rows().into_iter().map(|i| &all[i]).filter(|it| !it.heading).map(|it| it.label.clone()).collect()
    }
    /// The headings the Installed list shows now, top first.
    pub fn installed_headings(&self) -> Vec<String> {
        let all = self.inst_list.items();
        self.inst_list.rows().into_iter().map(|i| &all[i]).filter(|it| it.heading).map(|it| it.label.clone()).collect()
    }
    /// The person's own arrangement as the port gave it last.
    pub fn org(&self) -> &StoreOrg {
        &self.org
    }
    /// The key check of the page that is open, when it is one.
    pub fn probe_shown(&self) -> Option<&StoreProbe> {
        if let View::Probe(p, _) = &self.view {
            Some(p)
        } else {
            None
        }
    }
    /// The job that runs now, when there is one.
    pub fn working(&self) -> Option<&StoreJob> {
        self.running.as_ref().map(|r| &r.job)
    }
    pub fn drivers_info(&self) -> &DriversInfo {
        &self.drivers
    }
    pub fn publishers_shown(&self) -> &[PublisherRow] {
        &self.publishers
    }
    pub fn installed_search(&self) -> &str {
        self.inst_list.pick.filter()
    }
    pub fn settings(&self) -> &StoreSettings {
        &self.settings
    }
    pub fn type_filter(&self) -> Option<&'static str> {
        self.inst_type.map(|i| TYPE_LABELS[i])
    }
    pub fn form_open(&self) -> bool {
        self.form.is_some()
    }
    pub fn price(&self) -> Price {
        self.price
    }
    pub fn kind(&self) -> Option<&'static str> {
        self.kind.map(|i| KINDS[i])
    }
    pub fn trust(&self) -> Option<Trust> {
        self.trust
    }
    pub fn store_pick(&self) -> &str {
        &self.store_pick
    }
    /// The ids of the cards the list shows now, top first.
    pub fn shown(&self) -> Vec<String> {
        let all = self.list.items();
        self.list.rows().into_iter().map(|i| &all[i]).filter(|it| !it.heading).map(|it| it.label.clone()).collect()
    }
    /// The headings the Discover list shows now, top first.
    pub fn headings(&self) -> Vec<String> {
        let all = self.list.items();
        self.list.rows().into_iter().map(|i| &all[i]).filter(|it| it.heading).map(|it| it.label.clone()).collect()
    }
    pub fn search(&self) -> &str {
        self.list.pick.filter()
    }

    fn say(&mut self, m: impl Into<String>, ok: bool) {
        self.msg = Some((m.into(), ok));
    }

    fn item(&self, id: &str) -> Option<&CatalogItem> {
        self.items.iter().find(|i| i.id() == id)
    }

    /// Read the catalogs again: the chat or the usual screen may have installed or removed something since.
    pub fn load(&mut self) {
        self.on = self.port.catalog_on();
        self.stores = self.port.stores();
        if !self.store_pick.is_empty() && !self.stores.iter().any(|s| s.0 == self.store_pick) {
            // the store was removed or switched off: show all of them again
            self.store_pick.clear();
        }
        self.items = self.port.items(&self.store_pick);
        self.org = self.port.org();
        self.rebuild_list();
        self.load_installed();
        // what the open page shows may be gone
        if let View::Detail(id) = &self.view {
            if self.item(id).is_none() {
                self.view = View::Browse;
                self.say("That item is not in the catalogs any more.", false);
            }
        }
        if let View::InstalledItem(key) = &self.view {
            if self.installed_item(key).is_none() {
                self.view = View::Browse;
                self.say("That item is not installed any more.", false);
            }
        }
    }

    fn passes(&self, i: &CatalogItem) -> bool {
        (match self.price {
            Price::All => true,
            Price::Free => i.free,
            Price::Paid => !i.free,
        }) && self.kind.is_none_or(|k| i.kind == KINDS[k])
            && self.trust.is_none_or(|t| i.trust == t)
            && self.category.as_ref().is_none_or(|c| i.categories.contains(c))
            && self.publisher_pick.as_ref().is_none_or(|p| i.publisher == *p)
    }

    fn rebuild_list(&mut self) {
        let mut shown: Vec<&CatalogItem> = self.items.iter().filter(|i| self.passes(i)).collect();
        // featured first, then the new ones, then by the title the person sees
        let title_of = |i: &CatalogItem| self.org.title(&i.id(), &i.title).to_lowercase();
        shown.sort_by(|a, b| b.featured.cmp(&a.featured).then(b.new.cmp(&a.new)).then(title_of(a).cmp(&title_of(b))));
        let card = |i: &CatalogItem| -> Item {
            let key = i.id();
            let sub = [i.trust.label(), i.publisher.as_str(), kind_label(&i.kind), i.summary.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            let tags: Vec<String> = self.org.tags_of(&key).iter().map(|t| format!("#{t}")).collect();
            let group = self.org.group_of(&key).map(|g| g.name.clone()).unwrap_or_default();
            let detail = [if i.standing == Standing::Available { String::new() } else { i.standing.label() }, i.price.clone(), tags.join(" "), group].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            Item::new(&key, self.org.title(&key, &i.title)).with_sub(&sub).with_detail(&detail)
        };
        let (feat, rest): (Vec<&CatalogItem>, Vec<&CatalogItem>) = shown.into_iter().partition(|i| i.featured);
        let (new, rest): (Vec<&CatalogItem>, Vec<&CatalogItem>) = rest.into_iter().partition(|i| i.new);
        let mut rows: Vec<Item> = Vec::new();
        for (head, list) in [("Featured", feat), ("New", new), ("All apps", rest)] {
            if list.is_empty() {
                continue;
            }
            let folded = self.folded.contains(head);
            rows.push(Item::new(&format!("head:{head}"), head).with_heading().with_number(if folded { "[+]" } else { "[-]" }).with_detail(&list.len().to_string()));
            if !folded {
                rows.extend(list.into_iter().map(card));
            }
        }
        self.list.set_items(rows);
    }

    // ---- the chips

    fn cycle_price(&mut self) {
        self.price = match self.price {
            Price::All => Price::Free,
            Price::Free => Price::Paid,
            Price::Paid => Price::All,
        };
        self.rebuild_list();
    }

    fn cycle_kind(&mut self) {
        self.kind = match self.kind {
            None => Some(0),
            Some(i) if i + 1 < KINDS.len() => Some(i + 1),
            Some(_) => None,
        };
        self.rebuild_list();
    }

    fn cycle_trust(&mut self) {
        let all = [Trust::Official, Trust::Verified, Trust::Trusted, Trust::Community, Trust::Unsigned];
        self.trust = match self.trust {
            None => Some(all[0]),
            Some(t) => all.iter().position(|x| *x == t).and_then(|i| all.get(i + 1)).copied(),
        };
        self.rebuild_list();
    }

    /// The categories the catalogs' items list, at most eight, in order.
    fn categories(&self) -> Vec<String> {
        let mut v: Vec<String> = self.items.iter().flat_map(|i| i.categories.iter().cloned()).collect();
        v.sort();
        v.dedup();
        v.truncate(MAX_CATEGORIES);
        v
    }

    fn cycle_category(&mut self) {
        let all = self.categories();
        self.category = match &self.category {
            None => all.first().cloned(),
            Some(c) => all.iter().position(|x| x == c).and_then(|i| all.get(i + 1)).cloned(),
        };
        self.rebuild_list();
    }

    fn cycle_store(&mut self) {
        if self.stores.len() < 2 {
            return;
        }
        let at = self.stores.iter().position(|s| s.0 == self.store_pick);
        self.store_pick = match at {
            None => self.stores[0].0.clone(),
            Some(i) => self.stores.get(i + 1).map(|s| s.0.clone()).unwrap_or_default(),
        };
        self.port.set_store_choice(&self.store_pick);
        self.load();
    }

    fn store_label(&self) -> String {
        self.stores.iter().find(|s| s.0 == self.store_pick).map_or("All".to_string(), |s| s.1.clone())
    }

    // ---- actions

    fn open_detail(&mut self, id: &str) {
        if self.item(id).is_some() {
            self.scroll.to_top();
            self.rating = self.port.rating(id);
            self.view = View::Detail(id.to_string());
        }
    }

    fn go_browse(&mut self) {
        self.scroll.to_top();
        self.view = View::Browse;
    }

    fn open_activated(&mut self) {
        if let Some(id) = self.list.take_activated() {
            if let Some(head) = id.strip_prefix("head:") {
                // a heading folds or opens what is under it
                if !self.folded.remove(head) {
                    self.folded.insert(head.to_string());
                }
                self.rebuild_list();
            } else {
                self.open_detail(&id);
            }
        }
    }

    /// The item under the list's cursor, or the open page's.
    fn current(&self) -> Option<&CatalogItem> {
        match &self.view {
            View::Detail(id) => self.item(id),
            View::Browse => self.list.cursor_id().and_then(|id| self.item(id)),
            View::Review(card, _) => self.item(&format!("{}:{}", card.kind, card.name)),
            View::InstalledItem(_) | View::Update(_) | View::Probe(..) | View::Groups | View::Driver(_) | View::SetupPlan(_) | View::SetupRemove(_) | View::SetupDetails(_) | View::SetupClusters(_) => None,
        }
    }

    /// Read the package of the current item and show the review. Nothing is installed.
    pub fn start_review(&mut self) {
        let Some(it) = self.current().cloned() else { return };
        if let Standing::Link(_) = it.standing {
            if self.has_setup() {
                self.show_setup_tab(SetupTab::Software);
                self.say(format!("{} is installed from the Setup page: press its card's button.", it.title), true);
            } else {
                self.say("This one is installed from Setup on the usual Store screen (this computer has no Setup page here).", false);
            }
            return;
        }
        if !it.installable() && it.standing != Standing::Locked {
            let why = match it.standing {
                Standing::Installed => format!("{} is installed already.", it.title),
                Standing::Demo => "This is a made-up example: it cannot be installed, and nothing is sold here.".to_string(),
                _ if it.expired => "The catalog this came from has expired. Check for news to load a newer one.".to_string(),
                _ => format!("{} cannot be installed now.", it.title),
            };
            self.say(why, false);
            return;
        }
        let from_detail = matches!(self.view, View::Detail(_));
        self.start_job(StoreJob::Review { kind: it.kind.clone(), name: it.name.clone(), store: self.store_pick.clone() }, from_detail);
    }

    fn leave_review(&mut self, said: Option<&str>) {
        let back = match &self.view {
            View::Review(card, true) => Some(format!("{}:{}", card.kind, card.name)),
            _ => None,
        };
        self.scroll.to_top();
        self.view = match back {
            Some(id) if self.item(&id).is_some() => View::Detail(id),
            _ => View::Browse,
        };
        if let Some(s) = said {
            self.say(s, true);
        }
    }

    /// The person said Install on the review.
    pub fn confirm_install(&mut self) {
        let View::Review(card, _) = &self.view else { return };
        if !card.can_install() {
            return;
        }
        let (kind, name) = (card.kind.clone(), card.name.clone());
        match self.port.install(&kind, &name) {
            Ok(m) => {
                self.go_browse();
                self.load();
                self.say(m, true);
            }
            Err(e) => {
                self.leave_review(None);
                self.load();
                self.say(format!("Not installed: {e}"), false);
            }
        }
    }

    /// Ask before removing the open item or the one under the cursor.
    pub fn ask_remove(&mut self) {
        let Some(it) = self.current().cloned() else { return };
        if !matches!(it.standing, Standing::Installed | Standing::Update(_) | Standing::Disabled) {
            self.say(format!("{} is not installed.", it.title), false);
            return;
        }
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Remove {}?", it.title), &format!("Remove the {} \"{}\"? You can install it again from the store.", kind_label(&it.kind).to_lowercase(), it.title), "Remove", true));
        self.confirm = Some(Ask::Remove { kind: it.kind, name: it.name });
    }

    fn cancel_confirm(&mut self) {
        self.confirm = None;
        self.fade();
    }

    /// The card is answered: start its exit and keep it until `view` finds it closed.
    fn fade(&mut self) {
        if let Some(d) = self.dlg.take() {
            d.dismiss(self.now);
            self.fading = Some(d);
        }
    }

    /// The person said yes to the question.
    pub fn run_confirmed(&mut self) {
        self.fade();
        let Some(c) = self.confirm.take() else { return };
        match c {
            Ask::Remove { kind, name } => match self.port.remove(&kind, &name) {
                Ok(m) => {
                    self.load();
                    self.say(m, true);
                }
                Err(e) => self.say(e, false),
            },
            Ask::RemoveInstalled { key, .. } => self.remove_installed_now(&key, false, ""),
            Ask::UpdateAll => self.update_all_now(),
            Ask::Rollback { key } => self.rollback_now(&key),
            Ask::RestoreData { key, snapshot } => self.restore_now(&key, &snapshot),
            Ask::RemoveCatalog { id } => self.remove_catalog_now(&id),
            Ask::RemoveDriver { id } => self.remove_driver_now(&id),
            Ask::DeleteGroup { id } => self.delete_group_now(&id),
            Ask::Restart => self.restart_now(),
            Ask::SetupRemoveData { id, with_deps } => self.setup_remove_now(&id, true, with_deps),
            Ask::SetupCluster { id, name } => self.use_cluster_now(&id, &name),
        }
    }

    /// A button of a dialog with more than the usual two (the removal that has data).
    fn dialog_button(&mut self, i: usize) {
        let Some(Ask::RemoveInstalled { key, has_data: true }) = self.confirm.clone() else { return self.cancel_confirm() };
        self.fade();
        self.confirm = None;
        match i {
            1 => self.ask_delete_data(&key),
            2 => self.remove_installed_now(&key, false, ""),
            // F-SDK-9905: a copy of the data first; nothing is removed and the question comes back
            3 => {
                match self.port.export_data(&key) {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(e, false),
                }
                self.ask_remove_installed(&key);
            }
            _ => {}
        }
    }

    /// Look at the catalogs again over the network (a job: the screen goes on, with a progress line and a Cancel).
    pub fn refresh(&mut self) {
        self.start_job(StoreJob::Refresh, false);
    }

    fn dialog_event(&mut self, ev: &UiEvent) -> Flow {
        let many = matches!(self.confirm, Some(Ask::RemoveInstalled { has_data: true, .. }));
        match ev {
            UiEvent::Key(UiKey::Char('y')) if !many => {
                self.run_confirmed();
                return Flow::Stay;
            }
            UiEvent::Key(UiKey::Char('n')) => {
                self.cancel_confirm();
                return Flow::Stay;
            }
            _ => {}
        }
        let r = match (ev, self.dlg.as_mut()) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => self.run_confirmed(),
            DialogEvent::Button(i) => self.dialog_button(i),
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.cancel_confirm(),
            _ => {}
        }
        Flow::Stay
    }

    // ---- events

    fn browse_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.tabs.action(*a);
                self.apply_tab();
                return Flow::Stay;
            }
            UiEvent::Key(UiKey::Tab) => {
                let next = (self.tabs.selected() + 1) % self.sections.len();
                self.tabs.set_selected(next);
                self.apply_tab();
                return Flow::Stay;
            }
            _ => {}
        }
        match self.section {
            Section::Discover => self.discover_event(ev),
            Section::Installed => self.installed_event(ev),
            Section::Publishers => self.publishers_event(ev),
            Section::Settings => self.settings_event(ev),
            Section::Setup => self.setup_event(ev),
        }
    }

    /// The tab strip chose a page.
    fn apply_tab(&mut self) {
        let _ = self.tabs.take_changed();
        self.section = self.sections[self.tabs.selected().min(self.sections.len() - 1)];
        self.scroll.to_top();
        self.load();
    }

    /// Show the page of a section (the shell and the chat name one).
    pub fn show_section(&mut self, s: Section) {
        self.view = View::Browse;
        self.tabs.set_selected(self.sections.iter().position(|x| *x == s).unwrap_or(0));
        self.apply_tab();
    }

    fn discover_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.list.pick.filter().is_empty() {
                    return Flow::Back;
                }
                self.list.pick.set_filter("");
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
                self.open_activated();
            }
            // an Update goes through the same review as an install (what the new version asks for, all of it); Remove asks first in a dialog
            UiEvent::Action(A_ROW_INSTALL | A_ROW_UPDATE) => self.start_review(),
            UiEvent::Action(A_ROW_REMOVE) => self.ask_remove(),
            UiEvent::Action(A_REFRESH) => self.refresh(),
            UiEvent::Action(A_PRICE) => self.cycle_price(),
            UiEvent::Action(A_KIND) => self.cycle_kind(),
            UiEvent::Action(A_TRUST) => self.cycle_trust(),
            UiEvent::Action(A_STORE) => self.cycle_store(),
            UiEvent::Action(A_CATEGORY) => self.cycle_category(),
            UiEvent::Action(A_PUBLISHER) => {
                self.publisher_pick = None;
                self.rebuild_list();
            }
            UiEvent::Wheel(n) => {
                self.list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                self.list.gesture(g);
            }
            UiEvent::Text(t) => self.list.text(t),
            UiEvent::Key(k) => {
                self.list.key(*k);
                self.open_activated();
            }
            _ => {}
        }
        Flow::Stay
    }

    fn detail_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Left) | UiEvent::Action(A_BACK) => self.go_browse(),
            UiEvent::Key(UiKey::Char('i' | 'u')) | UiEvent::Action(A_INSTALL) => self.start_review(),
            UiEvent::Key(UiKey::Char('r')) | UiEvent::Action(A_REMOVE) => self.ask_remove(),
            UiEvent::Key(UiKey::Char('c')) | UiEvent::Action(A_REFRESH) => self.refresh(),
            UiEvent::Key(UiKey::Char('b')) | UiEvent::Action(A_BUY) => self.buy(),
            UiEvent::Key(UiKey::Char('n')) | UiEvent::Action(A_RENAME) => self.open_rename_current(),
            UiEvent::Key(UiKey::Char('t')) | UiEvent::Action(A_TAGS) => self.open_tags_current(),
            UiEvent::Key(UiKey::Char('g')) | UiEvent::Action(A_MOVE) => self.open_move_current(),
            UiEvent::Action(a) if self.rating_action(*a) => {}
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// The install review's dialog for `card`: the body is the review, the footer has the one main button (named by what the review needs) and Cancel, or only
    /// Close when the review refuses (F-SDK-9911). To remove: bring back the page (`View::Review` drawn by its own page).
    fn review_dialog(card: &ReviewCard) -> Dialog {
        let title = format!("{} “{}”?", if card.replaces.is_some() { "Update" } else { "Install" }, card.title);
        let footer = if card.can_install() {
            let label = match (card.replaces.is_some(), card.needs_ack(), !card.asks.is_empty()) {
                (true, true, _) => "Update anyway",
                (true, false, _) => "Update",
                (false, true, _) => "Install anyway",
                (false, false, true) => "Install and allow these",
                (false, false, false) => "Install",
            };
            Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new(label, "confirm", FooterRole::Primary).with_key_hint("y")])
        } else {
            Footer::Custom(vec![FooterButton::new("Close", "cancel", FooterRole::Primary).with_key_hint("Esc")])
        };
        let card = card.clone();
        Dialog::with_footer(A_REVIEW, &title, footer).size(DialogSize::Large).modal_strict().custom(move |c, th, m, r| draw_review_body(c, th, m, r.w, &card))
    }

    /// Make the review's dialog when a review is open and drop it when it is not.
    fn sync_review_dialog(&mut self) {
        match &self.view {
            View::Review(card, _) if self.review_dlg.is_none() => self.review_dlg = Some(StoreApp::review_dialog(card)),
            View::Review(..) => {}
            _ => self.review_dlg = None,
        }
    }

    fn review_event(&mut self, ev: &UiEvent) -> Flow {
        let can = matches!(&self.view, View::Review(c, _) if c.can_install());
        match ev {
            UiEvent::Key(UiKey::Char('n')) | UiEvent::Action(A_CANCEL | A_BACK) => {
                self.review_dlg = None;
                self.leave_review(Some("Nothing was installed."));
                return Flow::Stay;
            }
            UiEvent::Key(UiKey::Char('y')) => {
                if can {
                    self.confirm_install();
                }
                return Flow::Stay;
            }
            _ => {}
        }
        let r = match (ev, self.review_dlg.as_mut()) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            (UiEvent::Wheel(n), Some(d)) => {
                d.wheel(*n);
                DialogEvent::None
            }
            (UiEvent::Gesture(g), Some(d)) => {
                d.gesture(g);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => self.confirm_install(),
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.leave_review(Some("Nothing was installed.")),
            _ => {}
        }
        Flow::Stay
    }

    /// Open what the shell or the chat names: `kind:name` (the item's page).
    pub fn open(&mut self, item: &str) {
        self.load();
        self.cancel_confirm();
        self.form = None;
        self.section = Section::Discover;
        self.tabs.set_selected(0);
        self.list.pick.set_filter("");
        self.price = Price::All;
        self.kind = None;
        self.trust = None;
        self.rebuild_list();
        self.open_detail(item);
    }
}

// ---- drawing

/// Q-UX1 (owner 2026-12-03): the action buttons of the Store use one neutral colour. A button that is neither primary nor danger is drawn with the
/// text colour (a Material text button would take the accent, so the colours of the rows meant nothing); the accent stays on the one primary action
/// and the red on a destructive one. To remove: drop this function and its uses.
pub(crate) fn neutral<'a>(specs: &[ButtonSpec<'a>]) -> Vec<ButtonSpec<'a>> {
    specs
        .iter()
        .map(|b| {
            let mut b = b.clone();
            if !b.primary && !b.danger && b.variant.is_none() {
                b.variant = Some(widgets::ButtonVariant::Tonal);
            }
            b
        })
        .collect()
}

/// The two kinds of text under the buttons.
const TEXT_MAIN: u8 = 0;
const TEXT_MUTED: u8 = 1;
const TEXT_WARN: u8 = 2;
const TEXT_ERR: u8 = 3;

fn text_color(th: &Theme, k: u8) -> [u8; 4] {
    match k {
        TEXT_MUTED => th.muted,
        TEXT_WARN => th.amber,
        TEXT_ERR => th.err,
        _ => th.text,
    }
}

/// The colour a trust level is told in.
fn trust_color(th: &Theme, t: Trust) -> [u8; 4] {
    match t {
        Trust::Official | Trust::Verified => th.ok,
        Trust::Trusted => th.accent,
        Trust::Community | Trust::Developer => th.muted,
        Trust::Unsigned => th.amber,
        Trust::Revoked => th.err,
    }
}

fn standing_color(th: &Theme, s: &Standing) -> [u8; 4] {
    match s {
        Standing::Installed => th.ok,
        Standing::Update(_) => th.accent,
        Standing::Locked | Standing::Demo | Standing::Disabled => th.amber,
        Standing::Revoked => th.err,
        _ => th.muted,
    }
}

/// Wrapped text drawn at `x, y` in `w`: the new `y`.
#[allow(clippy::too_many_arguments)]
fn para(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, role: TypeRole, kind: u8, style: TextStyle, text: &str) -> f32 {
    let size = m.size(role);
    let mut y = y;
    for l in wrap(c, size, style, text, w) {
        c.text(x, y, size, text_color(th, kind), &l, style);
        y += m.leading(size);
    }
    y
}

/// A small heading in capitals.
fn heading(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, text: &str) -> f32 {
    let size = m.size(TypeRole::Caption);
    let t = fit(c, size, &text.to_uppercase(), TextStyle::Bold, w);
    c.text(0.0, y + m.gap(Space::Xs), size, th.accent, &t, TextStyle::Bold);
    y + m.leading(size) + m.gap(Space::Sm)
}

/// A line led by a coloured dot.
#[allow(clippy::too_many_arguments)]
fn dotted(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, dot: [u8; 4], kind: u8, style: TextStyle, text: &str) -> f32 {
    let size = m.size(TypeRole::Body);
    let d = m.gap(Space::Sm);
    let indent = d + m.gap(Space::Md);
    let lines = wrap(c, size, style, text, (w - indent).max(m.em(1.0)));
    c.rrect(Rect::new(0.0, y + (m.leading(size) - d) / 2.0, d, d), d / 2.0, dot);
    let mut ny = y;
    for l in &lines {
        c.text(indent, ny, size, text_color(th, kind), l, style);
        ny += m.leading(size);
    }
    ny
}

/// The body of the install review's dialog: who vouches, the checks, what it asks for, warnings and what is inside (F-SDK-9911; it was the page's body).
fn draw_review_body(c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, card: &ReviewCard) -> f32 {
    let gap = m.gap(Space::Sm);
    let mut y = 0.0;
    let small = m.size(TypeRole::Small);
    let tw = c.measure(small, card.trust.label(), TextStyle::Bold);
    c.text(0.0, y, small, trust_color(th, card.trust), card.trust.label(), TextStyle::Bold);
    let rest = fit(c, small, &format!("  {}", card.sub), TextStyle::Regular, (view_w - tw).max(0.0));
    c.text(tw, y, small, th.muted, &rest, TextStyle::Regular);
    y += m.leading(small) + gap;
    if let Some(why) = &card.refusal {
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_ERR, TextStyle::Bold, why) + gap;
    }
    y = heading(c, th, m, y, view_w, "Who vouches for it");
    for l in &card.vouches {
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, l);
    }
    y = heading(c, th, m, y + gap, view_w, "Checks");
    for (ok, l) in &card.checks {
        y = dotted(c, th, m, y, view_w, if *ok { th.ok } else { th.err }, if *ok { TEXT_MAIN } else { TEXT_ERR }, TextStyle::Regular, l);
    }
    y = heading(c, th, m, y + gap, view_w, if card.replaces.is_some() { "It asks for (all of it)" } else { "It asks for" });
    if card.asks.is_empty() {
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, "Nothing extra: no files, no network, no programs.");
    }
    for (words, hard) in &card.asks {
        let t = if *hard { format!("{words}  (every use still asks you)") } else { words.clone() };
        y = dotted(c, th, m, y, view_w, th.amber, TEXT_WARN, TextStyle::Bold, &t);
    }
    if !card.warnings.is_empty() {
        y = heading(c, th, m, y + gap, view_w, "Read before you go on");
        for l in &card.warnings {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, l);
        }
    }
    if !card.preview.is_empty() {
        y = heading(c, th, m, y + gap, view_w, "What is inside");
        for l in card.preview.iter().take(PREVIEW_LINES) {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, l);
        }
    }
    y + gap
}

impl StoreApp {
    /// The buttons at the top of a page: what the open item allows.
    fn buttons_for(&self) -> Vec<Btn> {
        let mut v = Vec::new();
        match &self.view {
            View::Browse => {}
            View::Detail(id) => {
                if let Some(it) = self.item(id) {
                    match &it.standing {
                        Standing::Update(_) => v.push(btn("Update", A_INSTALL, true, Some("u"))),
                        Standing::Available | Standing::Disabled if it.installable() => v.push(btn("Install", A_INSTALL, true, Some("i"))),
                        Standing::Locked => v.push(btn("Review (why locked)", A_INSTALL, false, Some("i"))),
                        _ => {}
                    }
                    if matches!(it.standing, Standing::Locked) {
                        v.push(btn("Buy", A_BUY, false, Some("b")));
                    }
                    if matches!(it.standing, Standing::Installed | Standing::Update(_) | Standing::Disabled) {
                        v.push(Btn { danger: true, ..btn("Remove", A_REMOVE, false, Some("r")) });
                    }
                    v.push(btn("Rename", A_RENAME, false, Some("n")));
                    v.push(btn("Tags", A_TAGS, false, Some("t")));
                    v.push(btn("Group", A_MOVE, false, Some("g")));
                }
                v.push(btn("Check for news", A_REFRESH, false, Some("c")));
            }
            View::InstalledItem(key) => v = self.installed_buttons(key),
            View::Update(card) => v = self.update_buttons(card),
            View::Probe(..) => {
                v.push(btn("The fingerprints match: add this store", A_PIN_PROBE, true, Some("y")));
                v.push(btn("Cancel", A_CANCEL, false, Some("Esc")));
            }
            View::Groups => v.push(btn("New group", A_NEW_GROUP, true, Some("n"))),
            View::Driver(id) => v = self.driver_buttons(id),
            View::SetupPlan(_) => v = self.plan_buttons(),
            // the review draws its own buttons: two of them can be switched off
            View::SetupRemove(_) => {}
            View::SetupDetails(_) | View::SetupClusters(_) => v.push(btn("Back", A_BACK, false, Some("Esc"))),
            // the review is a dialog: its buttons are the dialog's footer (`review_dialog`)
            View::Review(..) => {}
        }
        v
    }

    fn draw_buttons(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let list = self.buttons_for();
        if list.is_empty() {
            return y;
        }
        let specs: Vec<ButtonSpec> = list.iter().map(|b| ButtonSpec { danger: b.danger, key_hint: b.key, ..ButtonSpec::new(&b.label, b.action, b.primary) }).collect();
        widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &neutral(&specs)).bottom + m.gap(Space::Md)
    }

    fn draw_detail(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, id: &str) -> f32 {
        let Some(it) = self.item(id).cloned() else { return 0.0 };
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        // who vouches, where it stands, what it costs
        let small = m.size(TypeRole::Small);
        let mut x = 0.0;
        let parts: [(String, [u8; 4]); 3] = [(it.trust.label().to_string(), trust_color(th, it.trust)), (format!("  {}", it.standing.label()), standing_color(th, &it.standing)), (format!("  {} · {}", it.price, it.version), th.muted)];
        for (t, col) in &parts {
            let w = c.measure(small, t, TextStyle::Bold);
            c.text(x, y, small, *col, t, TextStyle::Bold);
            x += w;
        }
        y += m.leading(small) + gap;
        if !it.summary.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &it.summary) + gap;
        }
        for l in it.description.lines() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, l.trim_end());
        }
        match &it.standing {
            Standing::Locked => y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, "This app is paid and locked until its licence is added (Settings, Add a licence). Buy opens the seller's own page; IYAKKI never sees the payment."),
            Standing::Demo => y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, "This is a made-up example: it cannot be installed, and nothing is sold here."),
            Standing::Link(_) => y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, "This one is installed from Setup on the usual Store screen (the Setup page is not in the SDK app yet)."),
            _ if it.expired => y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, "The catalog this came from has expired. Check for news to load a newer one."),
            _ => {}
        }
        y = heading(c, th, m, y + gap, view_w, "What it can do");
        if it.permissions.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, if it.kind == "skill" { "Nothing: a skill is text the assistant reads. It runs nothing and asks for no access." } else { "No extra access is listed." });
        }
        for p in &it.permissions {
            y = dotted(c, th, m, y, view_w, th.amber, TEXT_WARN, TextStyle::Regular, p);
        }
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "This is what the catalog says. The install review reads the package itself and shows what it really asks for.");
        if !it.changelog.is_empty() {
            y = heading(c, th, m, y + gap, view_w, "What's new");
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &it.changelog);
        }
        y = heading(c, th, m, y + gap, view_w, "Details");
        let rows = [("Type", kind_label(&it.kind).to_string()), ("Licence", if it.license.is_empty() { "see the maker".into() } else { it.license.clone() }), ("Size", size_text(it.size)), ("Publisher", it.publisher.clone()), ("Catalog", it.source_name.clone())];
        for (k, v) in rows {
            if !v.is_empty() {
                y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &format!("{k}: {v}"));
            }
        }
        y = self.draw_mine(c, th, m, y + gap, view_w, &it.id());
        y + gap
    }

    /// The buttons of the card under the cursor, the first at the right end: what its item allows. An item that can be installed has Install; one with a newer
    /// version has Update and Remove; an installed one has Remove. On a narrow pane two buttons would squeeze the title out of the card, so only the first stays
    /// (the other is on the item's page).
    fn card_buttons(&self, c: &mut dyn Canvas, m: &Metrics, width: f32) -> Vec<(String, u32)> {
        let standing = self.list.cursor_id().and_then(|id| self.item(id)).map(|i| i.standing.clone());
        let mut v: Vec<(String, u32)> = match standing {
            Some(Standing::Update(_)) => vec![("Update".into(), A_ROW_UPDATE), ("Remove".into(), A_ROW_REMOVE)],
            Some(Standing::Installed | Standing::Disabled) => vec![("Remove".into(), A_ROW_REMOVE)],
            _ => vec![("Install".into(), A_ROW_INSTALL)],
        };
        let wanted: f32 = v.iter().map(|(l, _)| widgets::button_width(c, m, l) + m.gap(Space::Sm)).sum();
        if v.len() > 1 && wanted > width / 2.0 {
            v.truncate(1);
        }
        v
    }

    /// The chips and the Check button over the list: the bottom of the last row.
    fn draw_chips(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32) -> f32 {
        let price = match self.price {
            Price::All => "Price: All",
            Price::Free => "Price: Free",
            Price::Paid => "Price: Paid",
        };
        let kind = format!("Kind: {}", self.kind().map_or("All", kind_label));
        let trust = format!("Trust: {}", self.trust.map_or("All", |t| t.label()));
        let store = format!("Store: {}", self.store_label());
        let mut specs = vec![
            ButtonSpec::new(price, A_PRICE, self.price != Price::All),
            ButtonSpec::new(&kind, A_KIND, self.kind.is_some()),
            ButtonSpec::new(&trust, A_TRUST, self.trust.is_some()),
        ];
        let category = format!("Category: {}", self.category.as_deref().unwrap_or("All"));
        if !self.categories().is_empty() {
            specs.push(ButtonSpec::new(&category, A_CATEGORY, self.category.is_some()));
        }
        let publisher = format!("Publisher: {}", self.publisher_pick.as_deref().unwrap_or("All"));
        if self.publisher_pick.is_some() {
            specs.push(ButtonSpec::new(&publisher, A_PUBLISHER, true));
        }
        if self.stores.len() >= 2 {
            specs.push(ButtonSpec::new(&store, A_STORE, !self.store_pick.is_empty()));
        }
        specs.push(ButtonSpec::new("Check for news", A_REFRESH, false));
        widgets::button_flow(c, th, m, Rect::new(x, y, w, 0.0), &neutral(&specs)).bottom + m.gap(Space::Sm)
    }
}

impl StoreApp {
    /// The Discover page: the chips and the cards (or the sentence that the catalogs are off).
    fn draw_discover(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32, f32), size: (f32, f32), now_ms: u64) {
        let (x, mut y, width) = at;
        let (w, h) = size;
        let g = m.gutter();
        let mut cc = HitClip::over(c, PageView { w, top: 0.0, h }, m.min_target());
        if !self.on {
            let t = "The catalogs are switched off. An administrator turns them on in Settings, Store; then Discover lists what they offer.";
            para(&mut cc, th, m, x, y, width, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, t);
        } else {
            // the chips are left out of a pane too short to keep room for the cards
            let card_room = MIN_LIST_CARDS * (m.size(TypeRole::Body) + m.size(TypeRole::Small)) + m.control_h();
            let chips_end = self.draw_chips(&mut cc, th, m, x, y, width);
            if h - chips_end - g >= card_room {
                y = chips_end;
            }
            let room = Rect::new(x, y, width, (h - y - g).max(0.0));
            self.list.clock_ms = now_ms;
            self.list.row_buttons = self.card_buttons(&mut cc, m, width);
            self.list.draw(&mut cc, th, m, room);
        }
    }
}

impl UiApp for StoreApp {
    /// F-SDK-740 (lane LD): a finger drags the lists of this app (the shell gives it the finger's drags instead of wheel steps).
    fn wants_touch(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        StoreApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.setup_search_focused()
    }

    fn title(&self) -> String {
        "Store".into()
    }

    fn hint(&self) -> String {
        match &self.view {
            View::Browse => match self.section {
                Section::Discover => HINT.into(),
                Section::Installed => "type to search · ↑↓ choose · Enter opens or folds · Tab next page · Esc back".into(),
                Section::Publishers => "type to search · ↑↓ choose · Enter shows their apps · Tab next page · Esc back".into(),
                Section::Settings => "a add a catalog · f add a folder · g show catalog · d daily check · l licence · t trust a key · Tab next page".into(),
                Section::Setup => "1 2 3 switch Software, Hardware, Services · / search · a install all recommended · s start k3s · Tab next page · Esc back".into(),
            },
            View::InstalledItem(_) => "u update · t turn off or on · p pin · b go back a version · d restore data · r remove · Esc back".into(),
            View::Update(_) => "y or Enter update · n or Esc cancel · ↑↓ read".into(),
            View::Detail(_) => "i install · u update · r remove · b buy · n rename · t tags · g group · c check for news · Esc back".into(),
            View::Review(..) => "y install · n or Esc cancel · ↑↓ read · Tab changes the button".into(),
            View::Probe(..) => "y add this store (only when the fingerprints match) · n or Esc cancel".into(),
            View::Groups => "n new group · Esc back".into(),
            View::Driver(_) => "i install · r remove · Esc back".into(),
            View::SetupPlan(_) => "y or Enter install · n or Esc cancel · ↑↓ read".into(),
            View::SetupDetails(_) => "Esc back · ↑↓ read".into(),
            View::SetupClusters(_) => "Enter on a cluster uses it for installs (it asks first) · Esc back".into(),
            View::SetupRemove(_) => "y remove · d also delete the data · p remove what needs it first · n or Esc cancel · ↑↓ read".into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn open_item(&mut self, item: &str) {
        // Q-RETIRE-1208: the entries the shell and the other apps used on the old Store (`setup`, `setup:<card>`, a bare card id, `drivers`, `updates`,
        // `installed:<kind>:<name>`) land on the same pages here
        if self.has_setup() && (item == "setup" || item.starts_with("setup:") || self.is_setup_card(item)) {
            self.show_setup_tab(SetupTab::Software);
            return;
        }
        if item == "drivers" || item == "updates" || item.starts_with("installed:") {
            self.show_section(Section::Installed);
            let want = if item == "drivers" { TYPE_LABELS.iter().position(|t| *t == "Drivers") } else { None };
            if self.inst_type != want {
                self.inst_type = want;
                self.rebuild_installed();
                if self.drivers_shown() {
                    self.drivers = self.port.drivers();
                    self.rebuild_drivers();
                }
            }
            return;
        }
        self.open(item);
    }

    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        self.sync_review_dialog();
        if matches!(ev, UiEvent::Tick) {
            self.poll_job();
            self.refresh_plan();
            if self.refresh_setup_progress(cx.now_ms) {
                return Flow::Stay;
            }
            if self.last_ms.is_none_or(|t| cx.now_ms.saturating_sub(t) >= REFRESH_MS) {
                // the first beat only starts the clock: the catalogs were read when the app was made
                if self.last_ms.is_some() && self.dlg.is_none() && self.form.is_none() && self.running.is_none() && !matches!(self.view, View::Review(..) | View::Probe(..) | View::SetupPlan(_) | View::SetupRemove(_)) {
                    self.load();
                }
                self.last_ms = Some(cx.now_ms);
            }
            return Flow::Stay;
        }
        if matches!(ev, UiEvent::Action(A_DISMISS)) {
            self.msg = None;
            return Flow::Stay;
        }
        if self.running.is_some() {
            return self.job_event(ev);
        }
        if self.dlg.is_some() {
            return self.dialog_event(ev);
        }
        if self.form.is_some() {
            self.form_event(ev);
            return Flow::Stay;
        }
        match self.view {
            View::Browse => self.browse_event(ev),
            View::Detail(_) => self.detail_event(ev),
            View::Review(..) => self.review_event(ev),
            View::InstalledItem(_) => self.installed_item_event(ev),
            View::Update(_) => self.update_event(ev),
            View::Probe(..) => self.probe_event(ev),
            View::Groups => self.groups_event(ev),
            View::Driver(_) => self.driver_event(ev),
            View::SetupPlan(_) => self.plan_event(ev),
            View::SetupRemove(_) => self.remove_event(ev),
            View::SetupDetails(_) => self.details_event(ev),
            View::SetupClusters(_) => self.clusters_event(ev),
        }
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        self.sync_review_dialog();
        // F-SDK-9911: a review is a dialog over the page it came from: that page is drawn as usual and the dialog on top
        let review_over = match &self.view {
            View::Review(card, from_detail) => {
                let id = format!("{}:{}", card.kind, card.name);
                let under = if *from_detail && self.item(&id).is_some() { View::Detail(id) } else { View::Browse };
                Some(std::mem::replace(&mut self.view, under))
            }
            _ => None,
        };
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - BOTH_SIDES * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;

        // the head: the name of the store, or Back and the name of what is open
        match &self.view {
            View::Browse => {
                let big = m.size(TypeRole::Large);
                c.text(x, y, big, th.text, "Store", TextStyle::Bold);
                c.hit(Rect::new(x, y, width, m.leading(big)), Hit::new(0, "Store", Role::Text));
                y += m.leading(big) + gap;
            }
            other => {
                let title = match other {
                    View::Detail(id) => self.item(id).map(|i| self.org.title(id, &i.title).to_string()),
                    View::Review(card, _) => Some(format!("{} “{}”?", if card.replaces.is_some() { "Update" } else { "Install" }, card.title)),
                    View::InstalledItem(key) => self.installed_item(key).map(|i| self.org.title(&i.id(), &i.title).to_string()),
                    View::Update(card) => Some(format!("Update “{}”?", card.title)),
                    View::Probe(p, _) => Some(format!("Add the store “{}”?", p.name)),
                    View::Groups => Some("Your groups".to_string()),
                    View::Driver(id) => self.drivers.rows.iter().find(|r| r.id == *id).map(|r| r.title.clone()),
                    View::SetupPlan(p) => Some(p.title.clone()),
                    View::SetupRemove(r) => Some(format!("Remove {}?", r.title)),
                    View::SetupDetails(d) => Some(d.title.clone()),
                    View::SetupClusters(_) => Some("Where installs go".to_string()),
                    View::Browse => None,
                }
                .unwrap_or_default();
                let spec = ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) };
                let bw = widgets::button_width(c, &m, "Back").min(width);
                widgets::button_with(c, &th, &m, Rect::new(x, y, bw, m.control_h()), &spec);
                // Q-UX1 (owner 2026-12-03): a long title wraps onto more lines beside the Back button instead of ending in an ellipsis
                let big = m.size(TypeRole::Large);
                let tx = x + bw + gap;
                let tw = (x + width - tx).max(0.0);
                let lines = wrap(c, big, TextStyle::Bold, &title, tw);
                let block = m.leading(big) * lines.len().max(1) as f32;
                let top = y + ((m.control_h() - block) / 2.0).max(0.0);
                for (i, l) in lines.iter().enumerate() {
                    c.text(tx, top + i as f32 * m.leading(big), big, th.text, l, TextStyle::Bold);
                }
                c.hit(Rect::new(tx, y, tw, m.control_h().max(block)), Hit::new(0, title, Role::Text));
                y += m.control_h().max(block) + gap;
            }
        }

        // the answer to the last action
        if let Some((text, good)) = self.msg.clone() {
            let cap = m.size(TypeRole::Small);
            let rows = wrap(c, cap, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(MESSAGE_LINES) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        y = self.draw_job_banner(c, &th, &m, (x, y, width));

        if matches!(self.view, View::Browse) {
            y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, h)) + gap;
            if self.section == Section::Publishers {
                self.draw_publishers_page(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)), cx.now_ms);
            } else if self.section == Section::Installed {
                self.draw_installed_page(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)), cx.now_ms);
            } else if self.section == Section::Settings {
                self.draw_settings_page(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)));
            } else if self.section == Section::Setup {
                self.draw_setup_page(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)));
            } else {
                self.draw_discover(c, &th, &m, (x, y, width), (w, h), cx.now_ms);
            }
        } else {
            let room = Rect::new(x, y, width, (h - y - g).max(0.0));
            let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
            let state = self.view.clone();
            scroll.draw(c, &th, &m, room, &mut |cc0, view| {
                let mut cc = HitClip::over(cc0, view, m.min_target());
                match &state {
                    View::Detail(id) => self.draw_detail(&mut cc, &th, &m, view.w, id),
                    View::Review(..) => 0.0,
                    View::InstalledItem(key) => self.draw_installed_item(&mut cc, &th, &m, view.w, key),
                    View::Update(card) => self.draw_update(&mut cc, &th, &m, view.w, card),
                    View::Probe(p, _) => self.draw_probe(&mut cc, &th, &m, view.w, p),
                    View::Groups => self.draw_groups(&mut cc, &th, &m, view.w),
                    View::Driver(id) => self.draw_driver(&mut cc, &th, &m, view.w, id),
                    View::SetupPlan(p) => self.draw_plan(&mut cc, &th, &m, view.w, p),
                    View::SetupRemove(r) => self.draw_removal(&mut cc, &th, &m, view.w, r),
                    View::SetupDetails(d) => self.draw_details(&mut cc, &th, &m, view.w, d),
                    View::SetupClusters(l) => self.draw_clusters(&mut cc, &th, &m, view.w, l),
                    View::Browse => 0.0,
                }
            });
            self.scroll = scroll;
        }
        if let Some((_, f)) = &self.form {
            f.run(cx.now_ms);
            f.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some(review) = review_over {
            self.view = review;
            if let Some(d) = &self.review_dlg {
                d.run(cx.now_ms);
                d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            }
        }
        if let Some(d) = &self.dlg {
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

#[cfg(test)]
mod tests;
