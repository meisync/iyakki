//! The STORE port: what an SDK app needs of the catalogs, the reviews and the installs, and nothing else. The app never reads a catalog, never downloads a package and
//! never writes the installed list (the core rule): it is handed a [`StorePort`], and the port is the core's (the shell's port runs the same engine, the same review
//! rules and the same audit lines as the usual Store screen and the chat's `store_*` tools).
//!
//! The types are plain data of the SDK's own (no model crate): the port turns the store model's items and reviews into them. A review is what the person reads before
//! anything is installed; `install` installs exactly the item reviewed last, so an app cannot install something it has not shown. Every refusal is a sentence.
//!
//! [`MemStore`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the app and reads every
//! call (`calls()`); `set_down` makes every change refuse and `refuse_review` makes one item's review say why it cannot go on.

use std::cell::RefCell;
use std::rc::Rc;

pub use crate::storex::{clean, clean_tag, ALIAS_LEN, GROUP_COLOURS, MAX_GROUPS, MAX_TAGS_PER_ITEM, NAME_LEN, DriverFrom, DriverRow, DriversInfo, JobResult, JobStatus, OrgGroup, PublisherRow, Rating, StoreJob, StoreOrg, StoreProbe};

/// How far a package is vouched for, from the strongest to the weakest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Official,
    Verified,
    Trusted,
    Community,
    Unsigned,
    Developer,
    Revoked,
}

impl Trust {
    /// Every level, strongest first (the order the filter steps through).
    pub const ALL: [Trust; 7] = [Trust::Official, Trust::Verified, Trust::Trusted, Trust::Community, Trust::Unsigned, Trust::Developer, Trust::Revoked];

    pub fn label(self) -> &'static str {
        match self {
            Trust::Official => "Official",
            Trust::Verified => "Verified",
            Trust::Trusted => "Trusted",
            Trust::Community => "Community",
            Trust::Unsigned => "Unsigned",
            Trust::Developer => "Developer (local)",
            Trust::Revoked => "Revoked",
        }
    }
}

/// Where an item stands for this person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Available,
    Installed,
    /// Installed, and this newer version is in a catalog.
    Update(String),
    Disabled,
    /// Paid, and no licence on this device.
    Locked,
    /// A made-up example: shown, never installable.
    Demo,
    /// Opens another app to install (the Drivers page, a Setup card).
    Link(String),
    Revoked,
}

impl Standing {
    pub fn label(&self) -> String {
        match self {
            Standing::Available => "Available".into(),
            Standing::Installed => "Installed".into(),
            Standing::Update(v) => format!("Update {v}"),
            Standing::Disabled => "Turned off".into(),
            Standing::Locked => "Locked".into(),
            Standing::Demo => "DEMO".into(),
            Standing::Link(_) => "Opens Setup".into(),
            Standing::Revoked => "Revoked".into(),
        }
    }
}

/// One thing a catalog offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogItem {
    /// `skill`, `tool`, `mcp`, `cli`, `theme`, `extension` ...: with `name` it names the item.
    pub kind: String,
    pub name: String,
    pub title: String,
    pub summary: String,
    pub description: String,
    pub publisher: String,
    /// The catalog's source id and the name the person gave it.
    pub source: String,
    pub source_name: String,
    /// "Free", "$4 once" ...
    pub price: String,
    pub free: bool,
    pub trust: Trust,
    pub standing: Standing,
    pub version: String,
    pub size: u64,
    pub license: String,
    pub featured: bool,
    /// Among the newest of the catalog.
    pub new: bool,
    pub categories: Vec<String>,
    /// What the catalog says it can do, in words (the review reads the package itself).
    pub permissions: Vec<String>,
    pub changelog: String,
    /// The catalog has expired: it cannot be installed from until the catalogs are checked again.
    pub expired: bool,
}

impl CatalogItem {
    /// An available, free, community item with the given names; tests and the preview change what they need.
    pub fn plain(kind: &str, name: &str, title: &str) -> CatalogItem {
        CatalogItem {
            kind: kind.into(),
            name: name.into(),
            title: title.into(),
            summary: String::new(),
            description: String::new(),
            publisher: String::new(),
            source: "main".into(),
            source_name: "Main catalog".into(),
            price: "Free".into(),
            free: true,
            trust: Trust::Community,
            standing: Standing::Available,
            version: "1.0.0".into(),
            size: 0,
            license: String::new(),
            featured: false,
            new: false,
            categories: Vec::new(),
            permissions: Vec::new(),
            changelog: String::new(),
            expired: false,
        }
    }

    /// The id a list row and a call use.
    pub fn id(&self) -> String {
        format!("{}:{}", self.kind, self.name)
    }

    /// The item can be reviewed for an install now.
    pub fn installable(&self) -> bool {
        !self.expired && matches!(self.standing, Standing::Available | Standing::Update(_) | Standing::Disabled)
    }
}

/// What the person reads before anything is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewCard {
    pub kind: String,
    pub name: String,
    pub title: String,
    /// "Skill name 1.0 · 12 KB · for you".
    pub sub: String,
    pub trust: Trust,
    /// Who vouches for it, and the chain behind that.
    pub vouches: Vec<String>,
    /// The checks the program made: whether it passed, and the words.
    pub checks: Vec<(bool, String)>,
    /// What it asks for: the words and whether every use still asks the person.
    pub asks: Vec<(String, bool)>,
    /// Text the person must read before going on; any of it makes the install button say "anyway".
    pub warnings: Vec<String>,
    /// A short look at what is inside.
    pub preview: Vec<String>,
    /// Why it cannot go on, if it cannot.
    pub refusal: Option<String>,
    /// A paid app without a licence.
    pub locked: bool,
    /// The version installed now, when this replaces it.
    pub replaces: Option<String>,
}

impl ReviewCard {
    pub fn can_install(&self) -> bool {
        self.refusal.is_none()
    }

    /// The person must accept something beyond reading what it asks for.
    pub fn needs_ack(&self) -> bool {
        !self.warnings.is_empty() || matches!(self.trust, Trust::Unsigned | Trust::Community | Trust::Developer)
    }
}


/// How an installed item stands (the Installed page).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstStatus {
    On,
    Off,
    /// A newer version is in a catalog.
    Update(String),
    Revoked,
}

impl InstStatus {
    pub fn label(&self) -> String {
        match self {
            InstStatus::On => "On".into(),
            InstStatus::Off => "Turned off".into(),
            InstStatus::Update(v) => format!("Update {v}"),
            InstStatus::Revoked => "Revoked".into(),
        }
    }
}

/// One installed thing with what the lifecycle knows about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledItem {
    /// What the port knows it by (the installed key).
    pub key: String,
    /// `skill`, `tool`, `mcp` ...; with `name` it names the item.
    pub kind: String,
    pub name: String,
    pub title: String,
    /// The chip it is filed under: `Skills`, `MCP`, `CLI`, `Apps`, `Extensions`, `Drivers`.
    pub type_label: String,
    pub version: String,
    pub status: InstStatus,
    /// What the last check found: `Up to date`, `Update available`, `Source gone` ...
    pub check: String,
    pub publisher: String,
    pub summary: String,
    pub size: u64,
    /// Installed for everyone (false: for this person).
    pub shared: bool,
    /// Held at this version: updates skip it.
    pub pinned: Option<String>,
    /// The version kept for one rollback.
    pub previous: Option<String>,
    pub latest: Option<String>,
    pub changelog: String,
    /// Part of the system: cannot be removed or turned off.
    pub builtin: bool,
    pub removable: bool,
    pub can_toggle: bool,
    pub can_pin: bool,
    pub can_update: bool,
    /// Where it opens when it is an app the person can open: `(app id, item)`; the shell opens it.
    pub open: Option<(String, String)>,
    /// The categories its catalog gave it, and the name of the catalog it came from.
    pub categories: Vec<String>,
    pub source: String,
}

impl InstalledItem {
    pub fn id(&self) -> String {
        format!("{}:{}", self.kind, self.name)
    }
}

/// One copy of an installed item's data that the store took before an update (row F-SDK-1563).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataSnapshot {
    /// Its name, as the store keeps it (the one to put back).
    pub id: String,
    /// When it was taken, in seconds since 1970.
    pub taken: i64,
    pub files: u32,
    pub bytes: u64,
}

/// What an update would do, worked out from the real package before anything changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateCard {
    pub key: String,
    pub title: String,
    pub from: String,
    pub to: String,
    pub changelog: String,
    /// What the new version asks for that the installed one did not.
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
    /// The update comes from a store other than the one that installed it.
    pub from_other: Option<String>,
}

impl UpdateCard {
    /// The person must accept something beyond reading the card.
    pub fn needs_ack(&self) -> bool {
        !self.added.is_empty() || !self.warnings.is_empty() || self.from_other.is_some()
    }
}

/// What a removal would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveCard {
    pub key: String,
    pub title: String,
    pub removes: Vec<String>,
    /// Data folders (name, bytes) that stay unless the person chooses.
    pub data: Vec<(String, u64)>,
    pub vault: Vec<String>,
    /// Installed things that use it.
    pub dependents: Vec<String>,
    pub note: String,
}

impl RemoveCard {
    pub fn has_data(&self) -> bool {
        !self.data.is_empty() || !self.vault.is_empty()
    }
}

/// One catalog the person added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreSource {
    pub id: String,
    pub name: String,
    pub location: String,
    /// A folder or a USB stick (false: a web address).
    pub folder: bool,
    pub enabled: bool,
    /// Its key was checked and pinned (a private store).
    pub pinned: bool,
}

/// The Settings page's facts.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StoreSettings {
    /// This person may change them (an administrator).
    pub admin: bool,
    /// The catalog switch of Settings (Discover is also shown when a catalog is added).
    pub catalog_switch: bool,
    pub catalog_shown: bool,
    pub sources: Vec<StoreSource>,
    /// Once a day it asks only the stores the person added.
    pub daily_check: bool,
    /// Keys the person trusted: `(key, name)`.
    pub trusted_keys: Vec<(String, String)>,
    /// The IYAKKI release keys this build trusts: their ids.
    pub release_keys: Vec<String>,
    /// How fresh the revocation list is, in words.
    pub revocation: String,
    /// The catalog id that publishing goes to by default ("" for none).
    pub publish_target: String,
    /// The address of the official IYAKKI store, empty until the project publishes it.
    pub official_address: String,
    /// What the private store of this person is, in words.
    pub private_status: String,
    /// A licence the seller's page handed over is waiting to be added.
    pub licence_waiting: bool,
}

/// The words the type chips are filed under, in the order the Installed page shows them.
pub const TYPE_LABELS: [&str; 6] = ["Skills", "MCP", "CLI", "Apps", "Extensions", "Drivers"];

/// What the STORE app asks of the rest of the system. Every call that changes something is the person's own act, done by the core under their account; an `Err` is
/// the sentence to show.
pub trait StorePort {
    /// The catalogs are switched on (Discover is hidden until they are).
    fn catalog_on(&mut self) -> bool;
    /// The stores the person can look at: `(source id, name)`. Empty when there is only one catalog.
    fn stores(&mut self) -> Vec<(String, String)>;
    /// What the catalogs offer: the chosen store's items, or every store's when `store` is empty.
    fn items(&mut self, store: &str) -> Vec<CatalogItem>;
    /// Read the package of an item and make the review the person sees. Nothing is installed.
    fn review(&mut self, kind: &str, name: &str, store: &str) -> Result<ReviewCard, String>;
    /// Install the item reviewed last (the same one the call names): the sentence to show. The audit line is the port's.
    fn install(&mut self, kind: &str, name: &str) -> Result<String, String>;
    /// Remove an installed item.
    fn remove(&mut self, kind: &str, name: &str) -> Result<String, String>;
    /// Look at the catalogs again over the network: the sentence to show.
    fn refresh(&mut self) -> Result<String, String>;

    // ---- Installed (F-SDK-1560): what is installed, and the changes that ask the person first

    /// Everything installed that this person can see, with how each stands.
    fn installed(&mut self) -> Vec<InstalledItem>;
    /// Download and check the newer version of an installed item and say what it would change. Nothing is changed.
    fn plan_update(&mut self, key: &str) -> Result<UpdateCard, String>;
    /// Apply the update planned last for this key (refuses when none was planned).
    fn apply_update(&mut self, key: &str) -> Result<String, String>;
    /// What "Update all" would do: `(title, from -> to, will be updated)`.
    fn update_all_preview(&mut self) -> Vec<(String, String, bool)>;
    /// Update everything that can be updated without a new decision.
    fn update_all(&mut self) -> Result<String, String>;
    /// Go back to the version kept for one rollback.
    fn rollback(&mut self, key: &str) -> Result<String, String>;
    /// Hold an item at its version (`on`) or let updates take it again.
    fn set_pinned(&mut self, key: &str, on: bool) -> Result<String, String>;
    /// Turn an installed item off or on without removing it.
    fn set_enabled(&mut self, key: &str, on: bool) -> Result<String, String>;
    /// What removing would do (files, data, vault entries, what depends on it).
    fn plan_remove(&mut self, key: &str) -> Result<RemoveCard, String>;
    /// The copies of an installed item's data the store took before its updates, newest first (empty when it keeps no data).
    fn data_snapshots(&mut self, _key: &str) -> Result<Vec<DataSnapshot>, String> {
        Ok(Vec::new())
    }
    /// Put the item's data back as it was in a snapshot (the app has asked first). What is there now is kept beside it, never deleted.
    fn restore_data(&mut self, _key: &str, _snapshot: &str) -> Result<String, String> {
        Err("This store cannot put data back.".into())
    }
    /// Remove an installed item; its data is kept unless `delete_data`, which needs `typed` to be the item's name.
    fn remove_installed(&mut self, key: &str, delete_data: bool, typed: &str) -> Result<String, String>;
    /// F-SDK-9905: copy the item's data to a folder the person can reach before it is deleted; the sentence says where and how much. To remove: this method and the
    /// "Export its data first" button of the removal question.
    fn export_data(&mut self, _key: &str) -> Result<String, String> {
        Err("This store cannot export data.".into())
    }

    // ---- Settings (F-SDK-1561): the catalogs, the checks and the keys; changes are for administrators and the core refuses anyone else

    fn settings(&mut self) -> StoreSettings;
    /// Add a catalog by web address or by folder.
    fn add_catalog(&mut self, name: &str, location: &str, folder: bool) -> Result<String, String>;
    /// Switch a catalog on or off: whether it is on now.
    fn toggle_catalog(&mut self, id: &str) -> Result<bool, String>;
    fn remove_catalog(&mut self, id: &str) -> Result<String, String>;
    /// Show Discover (the catalog switch of Settings).
    fn set_catalog_shown(&mut self, on: bool) -> Result<String, String>;
    fn set_daily_check(&mut self, on: bool) -> Result<String, String>;
    /// Trust a publisher key (64 hexadecimal characters) under a name.
    fn trust_key(&mut self, key: &str, label: &str) -> Result<String, String>;
    /// Add a licence from a file the person may read.
    fn add_licence(&mut self, path: &str) -> Result<String, String>;

    // ---- the person's own arrangement (F-SDK-1563): titles, tags and groups; the keys are an item's `kind:name`

    fn org(&mut self) -> StoreOrg;
    /// Give an item a title of the person's own (empty takes it away).
    fn set_title(&mut self, key: &str, title: &str) -> Result<String, String>;
    /// Replace an item's tags (a text with the tags separated by commas or spaces; empty takes them away).
    fn set_tags(&mut self, key: &str, tags: &str) -> Result<String, String>;
    fn create_group(&mut self, name: &str) -> Result<String, String>;
    fn rename_group(&mut self, id: &str, name: &str) -> Result<String, String>;
    /// Delete a group; its items become ungrouped.
    fn delete_group(&mut self, id: &str) -> Result<String, String>;
    /// Fold or open a group: whether it is folded now.
    fn toggle_group(&mut self, id: &str) -> Result<bool, String>;
    /// The next of the group's colours.
    fn recolour_group(&mut self, id: &str) -> Result<String, String>;
    /// Put an item in a group (an empty `group` takes it out of every group).
    fn move_item(&mut self, key: &str, group: &str) -> Result<String, String>;
    /// Put an item in a group (empty: Ungrouped) at a place: before the item `before` of that group, or last when `before` is empty or not there (F-SDK-2481).
    fn place_item(&mut self, _key: &str, _group: &str, _before: &str) -> Result<String, String> {
        Err("This computer cannot put items in an order.".into())
    }
    /// Move an item one place up (`delta` -1) or down (+1) inside its group; `visible` is the group's items in the order they are listed now.
    fn nudge_item(&mut self, _key: &str, _visible: &[String], _delta: i32) -> Result<String, String> {
        Err("This computer cannot put items in an order.".into())
    }
    /// How the Installed list is grouped: "" (flat), "groups", "category", "kind" or "source".
    fn set_org_view(&mut self, view: &str) -> Result<String, String>;
    /// The store the person looked at last ("" for all), kept for them.
    fn store_choice(&mut self) -> String;
    fn set_store_choice(&mut self, id: &str);
    /// The person's own star rating of an item (private, sent nowhere).
    fn rating(&mut self, key: &str) -> Option<Rating>;
    /// Set the stars (1 to 5; the same number again is the app's to turn into 0) and the comment.
    fn set_rating(&mut self, key: &str, stars: u8, comment: &str) -> Result<String, String>;
    fn forget_rating(&mut self, key: &str) -> Result<String, String>;

    // ---- work off the drawing thread (F-SDK-1085, KI-1721): a read or a download runs on its own thread with a progress line; a read can be cancelled

    /// Start a job; refused with a sentence when another runs.
    fn job_start(&mut self, job: StoreJob) -> Result<(), String>;
    /// The answer of the finished job, once.
    fn job_poll(&mut self) -> Option<JobResult>;
    /// The running job, or `None`.
    fn job_status(&mut self) -> Option<JobStatus>;
    /// Stop a job that only reads: nothing changes and its answer is dropped. A job that changes something is not stopped (the sentence says why).
    fn job_cancel(&mut self) -> Result<String, String>;

    // ---- the rest of Settings and the Publishers page (F-SDK-1562)

    /// Add the store the last probe read, with its key pinned, only when `fingerprint` is the key's fingerprint the person compared.
    fn pin_probe(&mut self, name: &str, fingerprint: &str) -> Result<String, String>;
    /// Look for stores on the mounted USB sticks and add them: the sentence to show.
    fn find_sticks(&mut self) -> Result<String, String>;
    /// Publish to this catalog by default ("" clears it).
    fn set_publish_target(&mut self, id: &str) -> Result<String, String>;
    /// Add the licence text the person copied.
    fn add_licence_clipboard(&mut self) -> Result<String, String>;
    /// Add the licence the seller's page handed over.
    fn add_licence_waiting(&mut self) -> Result<String, String>;
    /// The address of the seller's checkout page for a paid app; the shell opens it in the browser (IYAKKI never handles the payment).
    fn buy_url(&mut self, kind: &str, name: &str) -> Result<String, String>;
    fn publishers(&mut self) -> Vec<PublisherRow>;

    // ---- the Drivers page (F-SDK-1563)

    fn drivers(&mut self) -> DriversInfo;
    /// Remove an installed driver pack (the app has asked first).
    fn remove_driver(&mut self, id: &str) -> Result<String, String>;

    // ---- the Setup page (F-SDK-1083)

    /// The Setup page's port: the building blocks of the system, hardware and services. `None`: this core has no Setup (the app then leaves the page out).
    fn setup(&mut self) -> Option<Box<dyn crate::setup::SetupPort>> {
        None
    }
}

#[derive(Default)]
struct Mem {
    items: Vec<CatalogItem>,
    stores: Vec<(String, String)>,
    on: bool,
    calls: Vec<String>,
    down: Option<String>,
    refusals: Vec<(String, String)>,
    warned: Vec<String>,
    last_review: Option<String>,
    arrivals: Vec<CatalogItem>,
    /// The version installed now, by item name, when it is not the catalog's.
    from: Vec<(String, String)>,
    pins: Vec<(String, String)>,
    previous: Vec<(String, String)>,
    /// Data folders an item keeps: `(item name, folder, bytes)`.
    data: Vec<(String, String, u64)>,
    /// `(item name, the installed item that uses it)`.
    dependents: Vec<(String, String)>,
    /// What the update of an item would newly ask for.
    adds: Vec<(String, Vec<String>)>,
    planned: Option<String>,
    settings: StoreSettings,
    org: StoreOrg,
    store_choice: String,
    ratings: Vec<(String, Rating)>,
    job: Option<StoreJob>,
    job_result: Option<JobResult>,
    held: bool,
    progress: String,
    probes: Vec<(String, StoreProbe)>,
    probe: Option<StoreProbe>,
    drivers: DriversInfo,
    clipboard: Option<String>,
    waiting: bool,
    sticks: Vec<String>,
    buys: Vec<(String, String)>,
    opens: Vec<(String, (String, String))>,
    sideload: Option<(String, String)>,
    /// `(item name, snapshot)`, oldest first.
    snapshots: Vec<(String, DataSnapshot)>,
    setup: Option<crate::setup::MemSetup>,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemStore(Rc<RefCell<Mem>>);

fn item(kind: &str, name: &str, title: &str, summary: &str, publisher: &str) -> CatalogItem {
    CatalogItem { summary: summary.into(), publisher: publisher.into(), size: 12_000, license: "Apache-2.0".into(), version: "1.2.0".into(), ..CatalogItem::plain(kind, name, title) }
}

impl MemStore {
    /// Catalogs on, one store, nothing in it.
    pub fn empty() -> MemStore {
        MemStore(Rc::new(RefCell::new(Mem { on: true, settings: StoreSettings { admin: true, catalog_shown: true, ..StoreSettings::default() }, ..Mem::default() })))
    }

    /// This store also has a Setup page, over the given in-memory port (keep a clone to read what it did).
    pub fn with_setup(self, setup: crate::setup::MemSetup) -> MemStore {
        self.0.borrow_mut().setup = Some(setup);
        self
    }

    /// Catalogs off: Discover is hidden.
    pub fn off() -> MemStore {
        let m = MemStore::empty();
        m.s().on = false;
        m
    }

    /// Seven items of two stores: a featured official skill, a new verified tool, an installed one, one with an update, a paid locked one, a made-up demo and a
    /// community server; the first two stores' names are "Main catalog" and "Work store".
    pub fn demo() -> MemStore {
        let m = MemStore::empty();
        {
            let mut s = m.0.borrow_mut();
            s.stores = vec![("main".into(), "Main catalog".into()), ("work".into(), "Work store".into())];
            let src = |id: &str, name: &str, loc: &str, folder: bool| StoreSource { id: id.into(), name: name.into(), location: loc.into(), folder, enabled: true, pinned: false };
            s.settings.sources = vec![src("main", "Main catalog", "https://store.example.test/catalog.json", false), src("work", "Work store", "/mnt/usb/work-store", true)];
            s.settings.catalog_switch = true;
            s.settings.trusted_keys = vec![("ab12cd34ef56ab12cd34ef56ab12cd34ef56ab12cd34ef56ab12cd34ef56ab12".into(), "Acme Labs".into())];
            s.settings.release_keys = vec!["iyakki-2026".into()];
            s.settings.revocation = "number 12, recent".into();
            s.from.push(("pdf-merge".into(), "1.0.0".into()));
            s.items.push(CatalogItem { trust: Trust::Official, featured: true, categories: vec!["Writing".into()], permissions: vec!["Nothing: it is text the assistant reads.".into()], description: "Helps the assistant write clear reports.\nIt adds a checklist and a tone guide.".into(), ..item("skill", "report-writer", "Report writer", "Clear reports from notes", "IYAKKI") });
            s.items.push(CatalogItem {
                trust: Trust::Verified,
                new: true,
                categories: vec!["Files".into()],
                permissions: vec!["Read files you choose".into(), "Run a program on this computer".into()],
                changelog: "Faster scans of large folders.".into(),
                ..item("tool", "folder-tidy", "Folder tidy", "Sorts a messy folder", "Acme Labs")
            });
            s.items.push(CatalogItem { trust: Trust::Trusted, standing: Standing::Installed, ..item("skill", "meeting-notes", "Meeting notes", "Minutes and action lists", "Notes Co") });
            s.items.push(CatalogItem { trust: Trust::Verified, standing: Standing::Update("2.0.0".into()), version: "2.0.0".into(), ..item("tool", "pdf-merge", "PDF merge", "Joins PDF files", "Acme Labs") });
            s.items.push(CatalogItem { trust: Trust::Verified, standing: Standing::Locked, price: "$4 once".into(), free: false, ..item("theme", "night-sky", "Night sky", "A dark theme with stars", "Pixel Works") });
            s.items.push(CatalogItem { trust: Trust::Unsigned, standing: Standing::Demo, ..item("skill", "example", "Example skill", "A made-up example", "Nobody") });
            s.items.push(CatalogItem { source: "work".into(), source_name: "Work store".into(), ..item("mcp", "ticket-server", "Ticket server", "Reads the team's tickets", "The team") });
            s.arrivals.push(item("skill", "fresh-arrival", "Fresh arrival", "Came with the last check", "IYAKKI"));
        }
        m
    }

    fn s(&self) -> std::cell::RefMut<'_, Mem> {
        self.0.borrow_mut()
    }

    fn change(&self, call: String) -> Result<std::cell::RefMut<'_, Mem>, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push(call);
        match s.down.clone() {
            Some(e) => Err(e),
            None => Ok(s),
        }
    }

    /// Replace the items.
    pub fn set_items(&self, items: Vec<CatalogItem>) {
        self.s().items = items;
    }
    /// Switch the catalogs on or off.
    pub fn set_on(&self, on: bool) {
        self.s().on = on;
    }
    /// Every change refuses with this sentence (`None`: works again).
    pub fn set_down(&self, why: Option<&str>) {
        self.s().down = why.map(str::to_string);
    }
    /// The review of this item says why it cannot go on.
    pub fn refuse_review(&self, name: &str, why: &str) {
        self.s().refusals.push((name.into(), why.into()));
    }
    /// The review of this item carries a warning (the install button says "anyway").
    pub fn warn_review(&self, name: &str) {
        self.s().warned.push(name.into());
    }
    /// Every call the app made, in order (`items`, `review skill:report-writer`, `install skill:report-writer` ...).
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    /// An administrator (the default) or not: the Settings changes refuse in words for anyone else.
    pub fn set_admin(&self, admin: bool) {
        self.s().settings.admin = admin;
    }
    /// The installed item keeps this data folder (what a removal offers to delete).
    pub fn set_data(&self, name: &str, folder: &str, bytes: u64) {
        self.s().data.push((name.into(), folder.into(), bytes));
    }
    /// This installed item is used by another (a removal warns).
    pub fn set_dependent(&self, name: &str, user: &str) {
        self.s().dependents.push((name.into(), user.into()));
    }
    /// The store took a copy of this item's data before an update.
    pub fn set_snapshot(&self, name: &str, id: &str, taken: i64, files: u32, bytes: u64) {
        self.s().snapshots.push((name.into(), DataSnapshot { id: id.into(), taken, files, bytes }));
    }
    /// A version is kept for one rollback.
    pub fn set_previous(&self, name: &str, version: &str) {
        self.s().previous.push((name.into(), version.into()));
    }
    /// The update of this item would newly ask for these things (the card asks the person).
    pub fn set_update_adds(&self, name: &str, adds: &[&str]) {
        self.s().adds.push((name.into(), adds.iter().map(|a| a.to_string()).collect()));
    }
    /// The settings as the port keeps them now.
    pub fn settings_now(&self) -> StoreSettings {
        self.0.borrow().settings.clone()
    }

    fn type_label(kind: &str) -> &'static str {
        match kind {
            "skill" => "Skills",
            "mcp" => "MCP",
            "cli" => "CLI",
            "tool" => "Apps",
            _ => "Extensions",
        }
    }

    fn installed_of(s: &Mem, it: &CatalogItem) -> Option<InstalledItem> {
        let version = s.from.iter().find(|(n, _)| *n == it.name).map_or_else(|| it.version.clone(), |(_, v)| v.clone());
        let status = match &it.standing {
            Standing::Installed => InstStatus::On,
            Standing::Update(v) => InstStatus::Update(v.clone()),
            Standing::Disabled => InstStatus::Off,
            Standing::Revoked => InstStatus::Revoked,
            _ => return None,
        };
        let pinned = s.pins.iter().find(|(n, _)| *n == it.name).map(|(_, v)| v.clone());
        let can_pin = it.kind != "theme";
        let latest = if let Standing::Update(v) = &it.standing { Some(v.clone()) } else { None };
        Some(InstalledItem {
            key: it.id(),
            kind: it.kind.clone(),
            name: it.name.clone(),
            title: it.title.clone(),
            type_label: Self::type_label(&it.kind).into(),
            version,
            check: if latest.is_some() { "Update available".into() } else { "Up to date".into() },
            can_update: latest.is_some() && pinned.is_none(),
            status,
            publisher: it.publisher.clone(),
            summary: it.summary.clone(),
            size: it.size,
            shared: false,
            pinned,
            previous: s.previous.iter().find(|(n, _)| *n == it.name).map(|(_, v)| v.clone()),
            latest,
            changelog: it.changelog.clone(),
            builtin: false,
            removable: true,
            can_toggle: true,
            can_pin,
            open: s.opens.iter().find(|(n, _)| *n == it.name).map(|(_, o)| o.clone()),
            categories: it.categories.clone(),
            source: if it.source_name.is_empty() { "Main catalog".into() } else { it.source_name.clone() },
        })
    }

    fn admin(&self, call: String) -> Result<std::cell::RefMut<'_, Mem>, String> {
        let s = self.change(call)?;
        if !s.settings.admin {
            return Err("Only administrators can change the store's settings.".into());
        }
        Ok(s)
    }
    /// The item as the port keeps it now.
    pub fn item(&self, name: &str) -> Option<CatalogItem> {
        self.0.borrow().items.iter().find(|i| i.name == name).cloned()
    }

    // ---- what the tests of the arrangement, the jobs, the key check and the Drivers page set up

    /// Held jobs do not answer until released (the screen shows the work line meanwhile).
    pub fn hold_jobs(&self, on: bool) {
        self.s().held = on;
    }
    /// The progress line of the running job.
    pub fn set_progress(&self, line: &str) {
        self.s().progress = line.into();
    }
    /// A store at this address answers with this key check.
    pub fn set_probe(&self, address: &str, probe: StoreProbe) {
        self.s().probes.push((address.into(), probe));
    }
    /// The person copied this text (a licence).
    pub fn set_clipboard(&self, text: Option<&str>) {
        self.s().clipboard = text.map(str::to_string);
    }
    /// A licence from the seller's page is waiting.
    pub fn set_licence_waiting(&self, on: bool) {
        let mut s = self.s();
        s.waiting = on;
        s.settings.licence_waiting = on;
    }
    /// These stores are on mounted sticks.
    pub fn set_sticks(&self, folders: &[&str]) {
        self.s().sticks = folders.iter().map(|f| f.to_string()).collect();
    }
    /// The seller's checkout page of a paid app.
    pub fn set_buy(&self, name: &str, url: &str) {
        self.s().buys.push((name.into(), url.into()));
    }
    /// An installed app opens in this app of the shell on this item.
    pub fn set_open(&self, name: &str, app: &str, item: &str) {
        self.s().opens.push((name.into(), (app.into(), item.into())));
    }
    /// The official store's address is published.
    pub fn set_official(&self, address: &str) {
        self.s().settings.official_address = address.into();
    }
    /// The Drivers page shows a machine with one driver from the catalog, one from a folder, one from the manufacturer's file, one installed and one that is only information.
    pub fn with_drivers(&self) -> MemStore {
        let row = |id: &str, title: &str, from: DriverFrom, installed: bool, item: Option<(&str, &str)>| DriverRow {
            id: id.into(),
            title: title.into(),
            summary: format!("The driver of the {title}"),
            availability: "Works with this machine".into(),
            status: if installed { "Installed".into() } else { "Not installed".into() },
            detail: "found by its hardware id".into(),
            installed,
            off: false,
            from,
            item: item.map(|(k, n)| (k.into(), n.into())),
            why: vec![format!("WHY {title}"), "It was found from the machine's product name and its devices.".into()],
        };
        {
            let mut s = self.s();
            s.drivers = DriversInfo {
                machine: "Example Computer Model 1".into(),
                rows: vec![
                    row("wifi-pack", "Wi-Fi card", DriverFrom::Catalog, false, Some(("extension", "wifi-pack"))),
                    row("sound-pack", "Sound chip", DriverFrom::Folder, false, None),
                    row("mac-facetimehd", "FaceTime camera", DriverFrom::File, false, None),
                    row("touch-pack", "Touch pad", DriverFrom::Catalog, true, Some(("extension", "touch-pack"))),
                    row("bios-note", "Firmware note", DriverFrom::Info, false, None),
                ],
            };
            let ext = |name: &str, title: &str, standing: Standing| CatalogItem { standing, ..item("extension", name, title, "A driver pack", "IYAKKI") };
            s.items.push(ext("wifi-pack", "Wi-Fi card", Standing::Available));
            s.items.push(ext("touch-pack", "Touch pad", Standing::Installed));
        }
        self.clone()
    }
    fn org_item_known(s: &Mem, key: &str) -> bool {
        s.items.iter().any(|i| i.id() == key)
    }
}


impl MemStore {
    fn probe_now(&mut self, address: &str) -> Result<StoreProbe, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push(format!("probe {address}"));
        if !address.starts_with("https://") && !address.starts_with("http://") {
            return Err("a store address starts with https:// (the portal link, or the address of its catalog.json)".into());
        }
        let p = s.probes.iter().find(|(a, _)| a == address).map(|(_, p)| p.clone()).ok_or_else(|| format!("Could not read the store's catalog: no answer from {address}"))?;
        s.probe = Some(p.clone());
        Ok(p)
    }

    /// The review of a package file: a card named after the file.
    fn sideload_card(&mut self, path: &str) -> Result<ReviewCard, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push(format!("review_file {path}"));
        if !path.starts_with('/') || !path.ends_with(".iyp") {
            return Err("That is not a package file (.iyp).".into());
        }
        let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".iyp").to_string();
        s.sideload = Some(("skill".into(), stem.clone()));
        s.last_review = Some(format!("skill:{stem}"));
        Ok(ReviewCard {
            kind: "skill".into(),
            name: stem.clone(),
            title: stem.clone(),
            sub: format!("skill {stem} · from a file"),
            trust: Trust::Unsigned,
            vouches: vec!["Nobody vouches for a package from a file: you chose it yourself.".into()],
            checks: vec![(true, "The package is well formed".into()), (false, "It is not signed by a publisher you trust".into())],
            asks: Vec::new(),
            warnings: vec!["This package did not come from a catalog. Only install it if you know where it is from.".into()],
            preview: vec![format!("{stem}: a package from {path}")],
            refusal: None,
            locked: false,
            replaces: None,
        })
    }

    /// The review of a driver pack made from a folder or the manufacturer's file.
    fn driver_card(&mut self, id: &str, dir: Option<&str>, file: Option<&str>) -> Result<ReviewCard, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push(format!("review_driver {id}"));
        let row = s.drivers.rows.iter().find(|r| r.id == id).cloned().ok_or("That driver pack is not here.")?;
        match (row.from, dir, file) {
            (DriverFrom::Folder, Some(d), _) if d.starts_with('/') => {}
            (DriverFrom::Folder, Some(_), _) => return Err("a folder is an absolute path such as /mnt/usb/firmware".into()),
            (DriverFrom::File, _, Some(f)) if f.starts_with('/') => {}
            (DriverFrom::File, _, Some(_)) => return Err("a file is an absolute path such as /mnt/usb/AppleCameraInterface".into()),
            _ => return Err(format!("{} does not install that way.", row.title)),
        }
        s.sideload = Some(("extension".into(), id.into()));
        s.last_review = Some(format!("extension:{id}"));
        Ok(ReviewCard {
            kind: "extension".into(),
            name: id.into(),
            title: row.title.clone(),
            sub: format!("driver pack {id}"),
            trust: Trust::Developer,
            vouches: vec!["Made on this computer from the files you gave.".into()],
            checks: vec![(true, "The files are read and checked".into())],
            asks: vec![("Load a driver into the system".into(), true)],
            warnings: Vec::new(),
            preview: vec![format!("{}: files for the driver", row.title)],
            refusal: None,
            locked: false,
            replaces: None,
        })
    }
}

impl StorePort for MemStore {
    fn setup(&mut self) -> Option<Box<dyn crate::setup::SetupPort>> {
        self.s().setup.clone().map(|s| Box::new(s) as Box<dyn crate::setup::SetupPort>)
    }

    fn catalog_on(&mut self) -> bool {
        self.s().on
    }

    fn stores(&mut self) -> Vec<(String, String)> {
        self.s().stores.clone()
    }

    fn items(&mut self, store: &str) -> Vec<CatalogItem> {
        let mut s = self.s();
        s.calls.push(format!("items {store}"));
        s.items.iter().filter(|i| store.is_empty() || i.source == store).cloned().collect()
    }

    fn review(&mut self, kind: &str, name: &str, _store: &str) -> Result<ReviewCard, String> {
        let mut s = self.s();
        s.calls.push(format!("review {kind}:{name}"));
        let Some(it) = s.items.iter().find(|i| i.kind == kind && i.name == name).cloned() else { return Err("That item is not in the catalogs any more.".into()) };
        if it.standing == Standing::Demo {
            return Err("This is a made-up example: it cannot be installed, and nothing is sold here.".into());
        }
        let refusal = s.refusals.iter().find(|(n, _)| *n == name).map(|(_, w)| w.clone()).or_else(|| (it.standing == Standing::Locked).then(|| "This is a paid app and there is no licence for it on this device.".to_string()));
        let warnings = if s.warned.iter().any(|n| *n == name) { vec!["It runs programs on this computer.".to_string()] } else { Vec::new() };
        s.last_review = Some(it.id());
        Ok(ReviewCard {
            kind: kind.into(),
            name: name.into(),
            title: it.title.clone(),
            sub: format!("{} {} {} · for you", it.kind, it.name, it.version),
            trust: it.trust,
            vouches: vec![format!("{} signed it.", if it.publisher.is_empty() { "Nobody" } else { &it.publisher })],
            checks: vec![(true, "The package matches the catalog".into()), (it.trust != Trust::Unsigned, "The signature is valid".into())],
            asks: it.permissions.iter().map(|p| (p.clone(), p.contains("Run a program"))).collect(),
            warnings,
            preview: vec![format!("{}: {}", it.title, it.summary)],
            refusal,
            locked: it.standing == Standing::Locked,
            replaces: matches!(it.standing, Standing::Update(_)).then(|| "1.0.0".to_string()),
        })
    }

    fn install(&mut self, kind: &str, name: &str) -> Result<String, String> {
        let mut s = self.change(format!("install {kind}:{name}"))?;
        if s.last_review.as_deref() != Some(&format!("{kind}:{name}")) {
            return Err("Review it first: nothing is installed without the review.".into());
        }
        if s.items.iter().all(|i| !(i.kind == kind && i.name == name)) && s.sideload.as_ref().is_some_and(|(k, n)| k == kind && n == name) {
            // a package from a file or a driver pack made from files: not in a catalog
            s.sideload = None;
            s.last_review = None;
            if let Some(r) = s.drivers.rows.iter_mut().find(|r| r.id == name) {
                r.installed = true;
                r.status = "Installed".into();
            }
            s.items.push(CatalogItem { standing: Standing::Installed, ..item(kind, name, name, "From a file", "") });
            return Ok(format!("Installed {name} 1.2.0."));
        }
        let it = s.items.iter_mut().find(|i| i.kind == kind && i.name == name).ok_or("That item is not in the catalogs any more.")?;
        it.standing = Standing::Installed;
        let t = format!("Installed {} {}.", it.title, it.version);
        s.last_review = None;
        if let Some(r) = s.drivers.rows.iter_mut().find(|r| r.id == name) {
            r.installed = true;
            r.status = "Installed".into();
        }
        Ok(t)
    }

    fn remove(&mut self, kind: &str, name: &str) -> Result<String, String> {
        let mut s = self.change(format!("remove {kind}:{name}"))?;
        let it = s.items.iter_mut().find(|i| i.kind == kind && i.name == name).ok_or("That item is not in the catalogs any more.")?;
        if !matches!(it.standing, Standing::Installed | Standing::Update(_) | Standing::Disabled) {
            return Err(format!("{} is not installed.", it.title));
        }
        it.standing = Standing::Available;
        Ok(format!("Removed {}.", it.title))
    }

    fn refresh(&mut self) -> Result<String, String> {
        let mut s = self.change("refresh".into())?;
        let n = s.arrivals.len();
        let more: Vec<CatalogItem> = s.arrivals.drain(..).collect();
        s.items.extend(more);
        Ok(if n == 0 { "Catalogs are up to date.".to_string() } else { format!("Catalogs are up to date. {n} new.") })
    }

    fn installed(&mut self) -> Vec<InstalledItem> {
        let mut s = self.s();
        s.calls.push("installed".into());
        s.items.iter().filter_map(|i| Self::installed_of(&s, i)).collect()
    }

    fn plan_update(&mut self, key: &str) -> Result<UpdateCard, String> {
        let mut s = self.change(format!("plan_update {key}"))?;
        let it = s.items.iter().find(|i| i.id() == key).cloned().ok_or("That is not installed.")?;
        let Standing::Update(to) = it.standing.clone() else { return Err(format!("{} is up to date as far as your catalogs say.", it.title)) };
        if s.pins.iter().any(|(n, _)| *n == it.name) {
            return Err(format!("{} is pinned. Unpin it first.", it.title));
        }
        let from = s.from.iter().find(|(n, _)| *n == it.name).map_or_else(|| it.version.clone(), |(_, v)| v.clone());
        let added = s.adds.iter().find(|(n, _)| *n == it.name).map(|(_, a)| a.clone()).unwrap_or_default();
        s.planned = Some(key.into());
        Ok(UpdateCard { key: key.into(), title: it.title.clone(), from, to, changelog: it.changelog.clone(), added, removed: Vec::new(), warnings: Vec::new(), from_other: None })
    }

    fn apply_update(&mut self, key: &str) -> Result<String, String> {
        let mut s = self.change(format!("apply_update {key}"))?;
        if s.planned.as_deref() != Some(key) {
            return Err("Look at what the update does first: nothing is updated without the card.".into());
        }
        s.planned = None;
        let name = key.split_once(':').map_or(key, |(_, n)| n).to_string();
        let it = s.items.iter_mut().find(|i| i.id() == key).ok_or("That is not installed.")?;
        let Standing::Update(to) = it.standing.clone() else { return Err("There is no update.".into()) };
        it.standing = Standing::Installed;
        let title = it.title.clone();
        let old = s.from.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone()).unwrap_or_default();
        s.from.retain(|(n, _)| *n != name);
        s.previous.retain(|(n, _)| *n != name);
        s.previous.push((name, old));
        Ok(format!("Updated {title} to {to}."))
    }

    fn update_all_preview(&mut self) -> Vec<(String, String, bool)> {
        let s = self.0.borrow();
        s.items
            .iter()
            .filter_map(|i| {
                let Standing::Update(to) = &i.standing else { return None };
                let from = s.from.iter().find(|(n, _)| *n == i.name).map_or_else(|| i.version.clone(), |(_, v)| v.clone());
                let ok = !s.pins.iter().any(|(n, _)| *n == i.name) && !s.adds.iter().any(|(n, a)| *n == i.name && !a.is_empty());
                Some((i.title.clone(), format!("{from} -> {to}"), ok))
            })
            .collect()
    }

    fn update_all(&mut self) -> Result<String, String> {
        let rows = self.update_all_preview();
        let mut s = self.change("update_all".into())?;
        let (mut done, mut skipped) = (0, 0);
        for (title, _, ok) in rows {
            if !ok {
                skipped += 1;
                continue;
            }
            if let Some(i) = s.items.iter_mut().find(|i| i.title == title) {
                let name = i.name.clone();
                i.standing = Standing::Installed;
                s.from.retain(|(n, _)| *n != name);
                done += 1;
            }
        }
        Ok(format!("{done} updated, {skipped} skipped, 0 failed."))
    }

    fn rollback(&mut self, key: &str) -> Result<String, String> {
        let mut s = self.change(format!("rollback {key}"))?;
        let name = key.split_once(':').map_or(key, |(_, n)| n).to_string();
        let Some((_, prev)) = s.previous.iter().find(|(n, _)| *n == name).cloned() else { return Err("No earlier version is kept to go back to.".into()) };
        s.previous.retain(|(n, _)| *n != name);
        s.from.retain(|(n, _)| *n != name);
        s.from.push((name.clone(), prev.clone()));
        s.pins.retain(|(n, _)| *n != name);
        s.pins.push((name, prev.clone()));
        Ok(format!("Went back to {prev} and pinned it there."))
    }

    fn set_pinned(&mut self, key: &str, on: bool) -> Result<String, String> {
        let mut s = self.change(format!("pin {key} {on}"))?;
        let it = s.items.iter().find(|i| i.id() == key).cloned().ok_or("That is not installed.")?;
        let inst = Self::installed_of(&s, &it).ok_or("That is not installed.")?;
        s.pins.retain(|(n, _)| *n != it.name);
        if on {
            if !inst.can_pin {
                return Err(format!("{} has nothing to update, so there is nothing to pin.", it.title));
            }
            s.pins.push((it.name.clone(), inst.version.clone()));
            Ok(format!("{} is pinned at {}: updates skip it.", it.title, inst.version))
        } else {
            Ok(format!("{} can be updated again.", it.title))
        }
    }

    fn set_enabled(&mut self, key: &str, on: bool) -> Result<String, String> {
        let mut s = self.change(format!("enable {key} {on}"))?;
        let it = s.items.iter_mut().find(|i| i.id() == key).ok_or("That is not installed.")?;
        match (&it.standing, on) {
            (Standing::Installed | Standing::Update(_), false) => it.standing = Standing::Disabled,
            (Standing::Disabled, true) => it.standing = Standing::Installed,
            (Standing::Installed | Standing::Update(_), true) => return Err(format!("{} is on already.", it.title)),
            (Standing::Disabled, false) => return Err(format!("{} is off already.", it.title)),
            _ => return Err(format!("{} is not installed.", it.title)),
        }
        Ok(format!("{} is {}.", it.title, if on { "on" } else { "off" }))
    }

    fn plan_remove(&mut self, key: &str) -> Result<RemoveCard, String> {
        let mut s = self.s();
        s.calls.push(format!("plan_remove {key}"));
        let it = s.items.iter().find(|i| i.id() == key).cloned().ok_or("That is not installed.")?;
        Self::installed_of(&s, &it).ok_or_else(|| format!("{} is not installed.", it.title))?;
        Ok(RemoveCard {
            key: key.into(),
            title: it.title.clone(),
            removes: vec![format!("its files ({})", it.name), "its entry in the installed list".into()],
            data: s.data.iter().filter(|(n, _, _)| *n == it.name).map(|(_, f, b)| (f.clone(), *b)).collect(),
            vault: Vec::new(),
            dependents: s.dependents.iter().filter(|(n, _)| *n == it.name).map(|(_, d)| d.clone()).collect(),
            note: String::new(),
        })
    }

    fn data_snapshots(&mut self, key: &str) -> Result<Vec<DataSnapshot>, String> {
        let mut s = self.s();
        s.calls.push(format!("data_snapshots {key}"));
        let name = key.split_once(':').map_or(key, |(_, n)| n).to_string();
        let it = s.items.iter().find(|i| i.id() == key).cloned().ok_or("That is not installed.")?;
        Self::installed_of(&s, &it).ok_or_else(|| format!("{} is not installed.", it.title))?;
        Ok(s.snapshots.iter().rev().filter(|(n, _)| *n == name).map(|(_, d)| d.clone()).collect())
    }

    fn restore_data(&mut self, key: &str, snapshot: &str) -> Result<String, String> {
        let s = self.change(format!("restore_data {key} {snapshot}"))?;
        let name = key.split_once(':').map_or(key, |(_, n)| n).to_string();
        let it = s.items.iter().find(|i| i.id() == key).cloned().ok_or("That is not installed.")?;
        Self::installed_of(&s, &it).ok_or_else(|| format!("{} is not installed.", it.title))?;
        if !s.snapshots.iter().any(|(n, d)| *n == name && d.id == snapshot) {
            return Err(format!("{} has no data copy named {snapshot}.", it.title));
        }
        Ok(format!("The data of {} is back as it was in {snapshot}. What was there is kept as .rolled-back-{snapshot}.", it.title))
    }

    fn export_data(&mut self, key: &str) -> Result<String, String> {
        let s = self.change(format!("export_data {key}"))?;
        let name = key.split_once(':').map_or(key, |(_, n)| n).to_string();
        let bytes: u64 = s.data.iter().filter(|(n, _, _)| *n == name).map(|(_, _, b)| *b).sum();
        Ok(format!("Copied the data of {name} ({bytes} bytes) to Documents/{name}-data."))
    }

    fn remove_installed(&mut self, key: &str, delete_data: bool, typed: &str) -> Result<String, String> {
        let mut s = self.change(format!("remove_installed {key} delete_data={delete_data}"))?;
        let name = key.split_once(':').map_or(key, |(_, n)| n).to_string();
        let it = s.items.iter().find(|i| i.id() == key).cloned().ok_or("That is not installed.")?;
        if Self::installed_of(&s, &it).is_none() {
            return Err(format!("{} is not installed.", it.title));
        }
        if delete_data && typed != name {
            return Err("To delete its data, type the item's name exactly.".into());
        }
        if delete_data {
            s.data.retain(|(n, _, _)| *n != name);
        }
        s.pins.retain(|(n, _)| *n != name);
        s.previous.retain(|(n, _)| *n != name);
        s.from.retain(|(n, _)| *n != name);
        if let Some(i) = s.items.iter_mut().find(|i| i.id() == key) {
            i.standing = Standing::Available;
        }
        Ok(format!("Removed {}. {}", it.title, if delete_data { "Its data was deleted." } else { "Its data was kept." }))
    }

    fn settings(&mut self) -> StoreSettings {
        self.s().settings.clone()
    }

    fn add_catalog(&mut self, name: &str, location: &str, folder: bool) -> Result<String, String> {
        let mut s = self.admin(format!("add_catalog {location}"))?;
        if !folder {
            return Err("A catalog by web address is read first and its key fingerprint is compared before it is added: use the key check.".into());
        }
        let ok = if folder { location.starts_with('/') && !location.contains("..") } else { location.starts_with("https://") || location.starts_with("http://") };
        if !ok {
            return Err(if folder { "a catalog folder is an absolute path such as /mnt/usb".to_string() } else { "a catalog address starts with https:// or http://".to_string() });
        }
        if s.settings.sources.iter().any(|c| c.location == location) {
            return Err("that catalog is already there".into());
        }
        let id = format!("src{}", s.settings.sources.len() + 1);
        let name = if name.trim().is_empty() { location.rsplit('/').find(|p| !p.is_empty()).unwrap_or("catalog").to_string() } else { name.trim().to_string() };
        s.settings.sources.push(StoreSource { id: id.clone(), name: name.clone(), location: location.into(), folder, enabled: true, pinned: false });
        s.stores.push((id, name.clone()));
        Ok(format!("Added {name}."))
    }

    fn toggle_catalog(&mut self, id: &str) -> Result<bool, String> {
        let mut s = self.admin(format!("toggle_catalog {id}"))?;
        let c = s.settings.sources.iter_mut().find(|c| c.id == id).ok_or("There is no such catalog.")?;
        c.enabled = !c.enabled;
        let on = c.enabled;
        let name = c.name.clone();
        s.stores.retain(|(i, _)| i != id);
        if on {
            s.stores.push((id.into(), name));
        }
        Ok(on)
    }

    fn remove_catalog(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.admin(format!("remove_catalog {id}"))?;
        let at = s.settings.sources.iter().position(|c| c.id == id).ok_or("There is no such catalog.")?;
        let c = s.settings.sources.remove(at);
        s.stores.retain(|(i, _)| i != id);
        Ok(format!("Removed {}.", c.name))
    }

    fn set_catalog_shown(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.admin(format!("catalog_shown {on}"))?;
        s.settings.catalog_switch = on;
        s.settings.catalog_shown = on || !s.settings.sources.is_empty();
        s.on = s.settings.catalog_shown;
        Ok(if on { "The catalog is shown: Discover is back.".into() } else { "The catalog switch is off.".into() })
    }

    fn set_daily_check(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.admin(format!("daily_check {on}"))?;
        s.settings.daily_check = on;
        Ok(if on { "Updates are looked for once a day, only at the stores you added.".into() } else { "No automatic checks. Nothing is fetched unless you ask.".into() })
    }

    fn trust_key(&mut self, key: &str, label: &str) -> Result<String, String> {
        let mut s = self.admin(format!("trust_key {label}"))?;
        if key.len() != 64 || !key.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("the key is 64 hexadecimal characters".into());
        }
        if label.trim().is_empty() {
            return Err("give the publisher's name".into());
        }
        s.settings.trusted_keys.push((key.to_lowercase(), label.trim().into()));
        Ok("Publisher key trusted. Packages signed by it show as Trusted.".into())
    }

    fn add_licence(&mut self, path: &str) -> Result<String, String> {
        let mut s = self.change(format!("add_licence {path}"))?;
        if !path.ends_with(".lic") {
            return Err("That is not a licence file.".into());
        }
        let it = s.items.iter_mut().find(|i| i.standing == Standing::Locked).ok_or("No paid app is waiting for a licence.")?;
        it.standing = Standing::Available;
        Ok(format!("Licence added for {}.", it.title))
    }

    fn org(&mut self) -> StoreOrg {
        self.s().org.clone()
    }

    fn set_title(&mut self, key: &str, title: &str) -> Result<String, String> {
        let mut s = self.change(format!("set_title {key}"))?;
        if !Self::org_item_known(&s, key) {
            return Err("That item is not in the catalogs or installed.".into());
        }
        if title.chars().filter(|c| !c.is_control()).count() > ALIAS_LEN {
            return Err(format!("A title is at most {ALIAS_LEN} characters."));
        }
        let t = clean(title, ALIAS_LEN);
        s.org.alias.retain(|(k, _)| k != key);
        if t.is_empty() {
            return Ok("The title is the real one again.".into());
        }
        s.org.alias.push((key.into(), t.clone()));
        Ok(format!("Called “{t}” here. Only you see this title."))
    }

    fn set_tags(&mut self, key: &str, tags: &str) -> Result<String, String> {
        let mut s = self.change(format!("set_tags {key}"))?;
        if !Self::org_item_known(&s, key) {
            return Err("That item is not in the catalogs or installed.".into());
        }
        let mut new: Vec<String> = tags.split(',').map(clean_tag).filter(|t| !t.is_empty()).collect();
        new.sort();
        new.dedup();
        if new.len() > MAX_TAGS_PER_ITEM {
            return Err(format!("An item can have at most {MAX_TAGS_PER_ITEM} tags."));
        }
        s.org.tags.retain(|(k, _)| k != key);
        let n = new.len();
        if n > 0 {
            s.org.tags.push((key.into(), new));
        }
        Ok(if n == 0 { "The tags are gone.".into() } else { format!("{n} tag{} kept.", if n == 1 { "" } else { "s" }) })
    }

    fn create_group(&mut self, name: &str) -> Result<String, String> {
        let mut s = self.change(format!("create_group {name}"))?;
        let name = clean(name, NAME_LEN);
        if name.is_empty() {
            return Err("A group needs a name.".into());
        }
        if s.org.groups.len() >= MAX_GROUPS {
            return Err(format!("There can be at most {MAX_GROUPS} groups."));
        }
        if s.org.groups.iter().any(|g| g.name.eq_ignore_ascii_case(&name)) || name.eq_ignore_ascii_case("ungrouped") {
            return Err(format!("There is already a group called “{name}”."));
        }
        let n = s.org.groups.iter().filter_map(|g| g.id.strip_prefix('g').and_then(|x| x.parse::<u32>().ok())).max().unwrap_or(0) + 1;
        let colour = (s.org.groups.len() as u8) % GROUP_COLOURS;
        s.org.groups.push(OrgGroup { id: format!("g{n}"), name: name.clone(), colour, collapsed: false });
        Ok(format!("Group “{name}” made."))
    }

    fn rename_group(&mut self, id: &str, name: &str) -> Result<String, String> {
        let mut s = self.change(format!("rename_group {id}"))?;
        let name = clean(name, NAME_LEN);
        if name.is_empty() {
            return Err("A group needs a name.".into());
        }
        if s.org.groups.iter().any(|g| g.id != id && g.name.eq_ignore_ascii_case(&name)) || name.eq_ignore_ascii_case("ungrouped") {
            return Err(format!("There is already a group called “{name}”."));
        }
        s.org.groups.iter_mut().find(|g| g.id == id).ok_or("There is no such group.")?.name = name.clone();
        Ok(format!("The group is called “{name}”."))
    }

    fn delete_group(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.change(format!("delete_group {id}"))?;
        let at = s.org.groups.iter().position(|g| g.id == id).ok_or("There is no such group.")?;
        let g = s.org.groups.remove(at);
        let n = s.org.assign.iter().filter(|(_, x)| x == id).count();
        s.org.assign.retain(|(_, x)| x != id);
        Ok(format!("Group “{}” deleted; {n} item{} ungrouped.", g.name, if n == 1 { " is" } else { "s are" }))
    }

    fn toggle_group(&mut self, id: &str) -> Result<bool, String> {
        let mut s = self.change(format!("toggle_group {id}"))?;
        let g = s.org.groups.iter_mut().find(|g| g.id == id).ok_or("There is no such group.")?;
        g.collapsed = !g.collapsed;
        Ok(g.collapsed)
    }

    fn recolour_group(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.change(format!("recolour_group {id}"))?;
        let g = s.org.groups.iter_mut().find(|g| g.id == id).ok_or("There is no such group.")?;
        g.colour = (g.colour + 1) % GROUP_COLOURS;
        Ok("The group has a new colour.".into())
    }

    fn move_item(&mut self, key: &str, group: &str) -> Result<String, String> {
        let mut s = self.change(format!("move_item {key} {group}"))?;
        if !Self::org_item_known(&s, key) {
            return Err("That item is not in the catalogs or installed.".into());
        }
        if group.is_empty() {
            s.org.assign.retain(|(k, _)| k != key);
            return Ok("It is in no group now.".into());
        }
        let name = s.org.groups.iter().find(|g| g.id == group).map(|g| g.name.clone()).ok_or("There is no such group.")?;
        s.org.assign.retain(|(k, _)| k != key);
        s.org.assign.push((key.into(), group.into()));
        Ok(format!("Moved to “{name}”."))
    }

    fn place_item(&mut self, key: &str, group: &str, before: &str) -> Result<String, String> {
        let mut s = self.change(format!("place_item {key} {group} {before}"))?;
        if !Self::org_item_known(&s, key) {
            return Err("That item is not in the catalogs or installed.".into());
        }
        let gname = if group.is_empty() {
            "Ungrouped".to_string()
        } else {
            s.org.groups.iter().find(|g| g.id == group).map(|g| g.name.clone()).ok_or("There is no such group.")?
        };
        s.org.assign.retain(|(k, _)| k != key);
        if !group.is_empty() {
            s.org.assign.push((key.into(), group.into()));
        }
        for (_, v) in s.org.order.iter_mut() {
            v.retain(|k| k != key);
        }
        let gk = if group.is_empty() { "-" } else { group };
        let at = match s.org.order.iter().position(|(g, _)| g == gk) {
            Some(i) => i,
            None => {
                s.org.order.push((gk.into(), Vec::new()));
                s.org.order.len() - 1
            }
        };
        let list = &mut s.org.order[at].1;
        match list.iter().position(|k| k == before) {
            Some(i) if !before.is_empty() => list.insert(i, key.into()),
            _ => list.push(key.into()),
        }
        Ok(format!("Put in “{gname}”."))
    }

    fn nudge_item(&mut self, key: &str, visible: &[String], delta: i32) -> Result<String, String> {
        let mut s = self.change(format!("nudge_item {key} {delta}"))?;
        let at = visible.iter().position(|k| k == key).ok_or("That item is not in the list.")?;
        let to = at as i32 + delta;
        if to < 0 || to >= visible.len() as i32 {
            return Ok(if delta < 0 { "It is first already.".into() } else { "It is last already.".into() });
        }
        let mut v = visible.to_vec();
        v.swap(at, to as usize);
        let g = s.org.group_of(key).map(|g| g.id.clone()).unwrap_or_else(|| "-".into());
        match s.org.order.iter_mut().find(|(x, _)| *x == g) {
            Some(e) => e.1 = v,
            None => s.org.order.push((g, v)),
        }
        Ok(if delta < 0 { "Moved up.".into() } else { "Moved down.".into() })
    }

    fn set_org_view(&mut self, view: &str) -> Result<String, String> {
        let mut s = self.change(format!("org_view {view}"))?;
        if !["", "flat", "groups", "category", "kind", "source"].contains(&view) {
            return Err("The list can be flat or grouped by your groups, category, kind or catalog.".into());
        }
        s.org.view = if view == "flat" { String::new() } else { view.into() };
        Ok("The list is arranged.".into())
    }

    fn store_choice(&mut self) -> String {
        self.s().store_choice.clone()
    }

    fn set_store_choice(&mut self, id: &str) {
        self.s().store_choice = id.into();
    }

    fn rating(&mut self, key: &str) -> Option<Rating> {
        self.s().ratings.iter().find(|(k, _)| k == key).map(|(_, r)| r.clone())
    }

    fn set_rating(&mut self, key: &str, stars: u8, comment: &str) -> Result<String, String> {
        let mut s = self.change(format!("set_rating {key} {stars}"))?;
        if stars > 5 {
            return Err("A rating is 1 to 5 stars.".into());
        }
        if comment.to_lowercase().contains("password") {
            return Err("A comment cannot hold a password or a key.".into());
        }
        s.ratings.retain(|(k, _)| k != key);
        s.ratings.push((key.into(), Rating { stars, comment: clean(comment, 280) }));
        Ok("Your rating is kept on this computer. It reaches nobody.".into())
    }

    fn forget_rating(&mut self, key: &str) -> Result<String, String> {
        let mut s = self.change(format!("forget_rating {key}"))?;
        s.ratings.retain(|(k, _)| k != key);
        Ok("Your rating is forgotten.".into())
    }

    fn job_start(&mut self, job: StoreJob) -> Result<(), String> {
        if self.0.borrow().job.is_some() {
            return Err("Wait for the current job to finish.".into());
        }
        let mut me = self.clone();
        let r = match &job {
            StoreJob::Refresh => JobResult::Text(me.refresh()),
            StoreJob::Review { kind, name, store } => JobResult::Review(me.review(kind, name, store)),
            StoreJob::PlanUpdate { key } => JobResult::Plan(me.plan_update(key)),
            StoreJob::ApplyUpdate { key } => JobResult::Text(me.apply_update(key)),
            StoreJob::UpdateAll => JobResult::Text(me.update_all()),
            StoreJob::Probe { address } => JobResult::Probe(me.probe_now(address)),
            StoreJob::ReviewFile { path, .. } => JobResult::Review(me.sideload_card(path.trim())),
            StoreJob::ReviewDriverFolder { id, dir } => JobResult::Review(me.driver_card(id, Some(dir.trim()), None)),
            StoreJob::ReviewDriverFile { id, path, accepted } => JobResult::Review(if *accepted { me.driver_card(id, None, Some(path.trim())) } else { Err("The licence was not accepted, so nothing was extracted.".into()) }),
        };
        let mut s = self.0.borrow_mut();
        s.job = Some(job);
        s.job_result = Some(r);
        Ok(())
    }

    fn job_poll(&mut self) -> Option<JobResult> {
        let mut s = self.0.borrow_mut();
        if s.held || s.job.is_none() {
            return None;
        }
        s.job = None;
        s.job_result.take()
    }

    fn job_status(&mut self) -> Option<JobStatus> {
        let s = self.0.borrow();
        s.job.as_ref().map(|j| JobStatus { label: j.label().into(), line: s.progress.clone(), can_cancel: j.cancellable() })
    }

    fn job_cancel(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push("job_cancel".into());
        match s.job.clone() {
            None => Err("Nothing is running.".into()),
            Some(j) if !j.cancellable() => Err("This change cannot be stopped half-way: it is put right by itself if it fails.".into()),
            Some(_) => {
                s.job = None;
                s.job_result = None;
                s.last_review = None;
                s.planned = None;
                s.probe = None;
                Ok("Cancelled. Nothing was changed.".into())
            }
        }
    }

    fn pin_probe(&mut self, name: &str, fingerprint: &str) -> Result<String, String> {
        let mut s = self.admin("pin_probe".into())?;
        let Some(p) = s.probe.clone() else { return Err("Read the store first: nothing is added without its key check.".into()) };
        let norm = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
        if norm(fingerprint) != norm(&p.fingerprint) {
            return Err("The fingerprint does not match this store's key: nothing was added.".into());
        }
        if s.settings.sources.iter().any(|c| c.location == p.address) {
            return Err("that catalog is already there".into());
        }
        let id = format!("src{}", s.settings.sources.len() + 1);
        let shown = if name.trim().is_empty() { p.name.clone() } else { name.trim().to_string() };
        s.settings.sources.push(StoreSource { id: id.clone(), name: shown.clone(), location: p.address.clone(), folder: false, enabled: true, pinned: true });
        s.stores.push((id, shown.clone()));
        s.probe = None;
        Ok(format!("Added {shown} with its key pinned."))
    }

    fn find_sticks(&mut self) -> Result<String, String> {
        let mut s = self.admin("find_sticks".into())?;
        let found = s.sticks.clone();
        if found.is_empty() {
            return Err("No store found on mounted sticks. Plug one in and try again.".into());
        }
        let mut added = 0;
        for f in &found {
            if s.settings.sources.iter().any(|c| c.location == *f) {
                continue;
            }
            let id = format!("src{}", s.settings.sources.len() + 1);
            s.settings.sources.push(StoreSource { id: id.clone(), name: "USB stick".into(), location: f.clone(), folder: true, enabled: true, pinned: false });
            s.stores.push((id, "USB stick".into()));
            added += 1;
        }
        Ok(format!("Found {} store(s) on sticks, {added} added.", found.len()))
    }

    fn set_publish_target(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.admin(format!("publish_target {id}"))?;
        if id.is_empty() {
            s.settings.publish_target.clear();
            return Ok("Publishing has no default catalog now.".into());
        }
        let Some(c) = s.settings.sources.iter().find(|c| c.id == id).cloned() else { return Err("There is no such catalog.".into()) };
        if !c.pinned {
            return Err("Publishing goes only to a private catalog whose key was checked.".into());
        }
        s.settings.publish_target = id.into();
        Ok(format!("Publishing goes to {} by default.", c.name))
    }

    fn add_licence_clipboard(&mut self) -> Result<String, String> {
        let mut s = self.change("add_licence_clipboard".into())?;
        let Some(t) = s.clipboard.clone() else { return Err("The clipboard has no text. Copy the licence first, or choose a file.".into()) };
        if !t.contains("LICENCE") {
            return Err("That text is not a licence.".into());
        }
        let it = s.items.iter_mut().find(|i| i.standing == Standing::Locked).ok_or("No paid app is waiting for a licence.")?;
        it.standing = Standing::Available;
        Ok(format!("Licence added for {}.", it.title))
    }

    fn add_licence_waiting(&mut self) -> Result<String, String> {
        let mut s = self.change("add_licence_waiting".into())?;
        if !s.waiting {
            return Err("No licence is waiting. When a seller's page hands one over it waits here.".into());
        }
        s.waiting = false;
        s.settings.licence_waiting = false;
        let it = s.items.iter_mut().find(|i| i.standing == Standing::Locked).ok_or("No paid app is waiting for a licence.")?;
        it.standing = Standing::Available;
        Ok(format!("Licence added for {}.", it.title))
    }

    fn buy_url(&mut self, kind: &str, name: &str) -> Result<String, String> {
        let s = self.change(format!("buy {kind}:{name}"))?;
        let it = s.items.iter().find(|i| i.kind == kind && i.name == name).cloned().ok_or("That item is not in the catalogs any more.")?;
        if it.standing != Standing::Locked {
            return Err("Buying is only for a paid app that is locked. Demo apps are made up and nothing is sold.".into());
        }
        s.buys.iter().find(|(n, _)| *n == name).map(|(_, u)| u.clone()).ok_or_else(|| "Buying is not possible: the seller gave no checkout page.".to_string())
    }

    fn publishers(&mut self) -> Vec<PublisherRow> {
        let s = self.0.borrow();
        let mut v: Vec<PublisherRow> = Vec::new();
        for i in s.items.iter().filter(|i| !i.publisher.is_empty()) {
            match v.iter_mut().find(|p| p.name == i.publisher) {
                Some(p) => p.apps += 1,
                None => v.push(PublisherRow { id: i.publisher.to_lowercase().replace(' ', "-"), name: i.publisher.clone(), trust: i.trust, apps: 1, url: String::new() }),
            }
        }
        v.sort_by_key(|p| p.name.to_lowercase());
        v
    }

    fn drivers(&mut self) -> DriversInfo {
        self.s().drivers.clone()
    }

    fn remove_driver(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.change(format!("remove_driver {id}"))?;
        let row = s.drivers.rows.iter_mut().find(|r| r.id == id).ok_or("That driver pack is not here.")?;
        if !row.installed {
            return Err(format!("{} is not installed.", row.title));
        }
        row.installed = false;
        row.status = "Not installed".into();
        let t = row.title.clone();
        if let Some(i) = s.items.iter_mut().find(|i| i.name == id) {
            i.standing = Standing::Available;
        }
        Ok(format!("Removed {t}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_install_needs_the_review_of_the_same_item_first() {
        let mut m = MemStore::demo();
        assert!(m.install("skill", "report-writer").unwrap_err().contains("Review it first"));
        m.review("skill", "report-writer", "").unwrap();
        assert!(m.install("tool", "folder-tidy").is_err());
        assert_eq!(m.install("skill", "report-writer").unwrap(), "Installed Report writer 1.2.0.");
        assert!(m.install("skill", "report-writer").is_err(), "the review is used up");
        assert_eq!(m.item("report-writer").unwrap().standing, Standing::Installed);
    }

    #[test]
    fn a_demo_and_a_locked_item_cannot_go_on_and_say_why() {
        let mut m = MemStore::demo();
        assert!(m.review("skill", "example", "").unwrap_err().contains("made-up"));
        let r = m.review("theme", "night-sky", "").unwrap();
        assert!(!r.can_install() && r.locked);
    }

    #[test]
    fn the_store_filter_keeps_one_catalogs_items_and_a_refresh_brings_new_ones() {
        let mut m = MemStore::demo();
        assert_eq!(m.items("work").len(), 1);
        assert_eq!(m.items("").len(), 7);
        assert!(m.refresh().unwrap().contains("1 new"));
        assert_eq!(m.items("").len(), 8);
        m.set_down(Some("The store is read-only."));
        assert_eq!(m.remove("skill", "meeting-notes").unwrap_err(), "The store is read-only.");
    }

    #[test]
    fn an_update_needs_its_card_first_and_a_rollback_goes_back() {
        let mut m = MemStore::demo();
        assert!(m.apply_update("tool:pdf-merge").unwrap_err().contains("first"));
        let c = m.plan_update("tool:pdf-merge").unwrap();
        assert_eq!((c.from.as_str(), c.to.as_str(), c.needs_ack()), ("1.0.0", "2.0.0", false));
        assert_eq!(m.apply_update("tool:pdf-merge").unwrap(), "Updated PDF merge to 2.0.0.");
        assert!(m.apply_update("tool:pdf-merge").is_err(), "the plan is used up");
        assert_eq!(m.installed().iter().find(|i| i.name == "pdf-merge").unwrap().previous.as_deref(), Some("1.0.0"));
        assert!(m.rollback("tool:pdf-merge").unwrap().contains("1.0.0"));
    }

    #[test]
    fn removing_with_data_needs_the_name_typed_and_settings_changes_refuse_for_a_non_administrator() {
        let mut m = MemStore::demo();
        m.set_data("meeting-notes", "meeting-notes-data", 2048);
        assert!(m.plan_remove("skill:meeting-notes").unwrap().has_data());
        assert!(m.remove_installed("skill:meeting-notes", true, "wrong").unwrap_err().contains("type the item's name"));
        assert!(m.remove_installed("skill:meeting-notes", true, "meeting-notes").unwrap().contains("data was deleted"));
        m.set_admin(false);
        assert!(m.add_catalog("x", "https://a.example/c.json", false).unwrap_err().contains("administrators"));
        assert_eq!(m.settings().sources.len(), 2);
    }
}
