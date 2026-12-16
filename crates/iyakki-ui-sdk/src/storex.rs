//! More of the STORE port (rows F-SDK-1081, 1082, 1085, 1562, 1563): the person's own arrangement of what is installed (titles, tags, groups), the work the port runs off the
//! drawing thread (a catalog read, a package download, an update) with a progress line and a Cancel, the key check of a store added by address, the publishers, and the Drivers
//! page. Plain data of the SDK's own, like `store.rs`: the shell's port turns the store model's types into them, and `MemStore` keeps them in memory.
//!
//! **Nothing here changes anything by itself.** A job that changes something (an update, Update all) is only started by the app after the person said yes; a job that only reads
//! (a review, a plan, a probe, a refresh) can be cancelled and leaves everything as it was.

use crate::store::{ReviewCard, Trust, UpdateCard};

/// The most groups, tags on an item, and the longest tag, group name and own title (the same limits as the usual Store screen's arrangement file).
pub const MAX_GROUPS: usize = 32;
pub const MAX_TAGS_PER_ITEM: usize = 8;
pub const TAG_LEN: usize = 24;
pub const NAME_LEN: usize = 24;
pub const ALIAS_LEN: usize = 40;
/// How many colours a group can have (the app maps each to a role of the look).
pub const GROUP_COLOURS: u8 = 8;

/// One group of the person's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgGroup {
    pub id: String,
    pub name: String,
    /// 0 to `GROUP_COLOURS - 1`.
    pub colour: u8,
    pub collapsed: bool,
}

/// The person's own arrangement of the store: titles they gave, tags, groups, which group each item is in, and how the list is grouped ("" is flat).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StoreOrg {
    pub groups: Vec<OrgGroup>,
    /// `(item key, tags)`.
    pub tags: Vec<(String, Vec<String>)>,
    /// `(item key, the person's own title)`.
    pub alias: Vec<(String, String)>,
    /// `(item key, group id)`.
    pub assign: Vec<(String, String)>,
    /// "", "groups", "category", "kind" or "source".
    pub view: String,
    /// `(group id or "-" for Ungrouped, the item keys in the order the person put them)` (F-SDK-2481).
    pub order: Vec<(String, Vec<String>)>,
}

impl StoreOrg {
    /// The title to show: the person's own, or the real one.
    pub fn title<'a>(&'a self, key: &str, real: &'a str) -> &'a str {
        self.alias.iter().find(|(k, _)| k == key).map_or(real, |(_, t)| t.as_str())
    }

    pub fn alias_of(&self, key: &str) -> Option<&str> {
        self.alias.iter().find(|(k, _)| k == key).map(|(_, t)| t.as_str())
    }

    pub fn tags_of(&self, key: &str) -> &[String] {
        self.tags.iter().find(|(k, _)| k == key).map_or(&[], |(_, t)| t.as_slice())
    }

    /// Sort `keys` (all of one group, `None` for Ungrouped) by the person's order; items without a place keep their given order after those with one.
    pub fn arrange(&self, group: Option<&str>, keys: Vec<String>) -> Vec<String> {
        let id = group.unwrap_or("-");
        let saved = self.order.iter().find(|(g, _)| g == id).map(|(_, v)| v.clone()).unwrap_or_default();
        let mut placed: Vec<String> = saved.into_iter().filter(|k| keys.contains(k)).collect();
        for k in keys {
            if !placed.contains(&k) {
                placed.push(k);
            }
        }
        placed
    }

    pub fn group_of(&self, key: &str) -> Option<&OrgGroup> {
        let id = self.assign.iter().find(|(k, _)| k == key).map(|(_, g)| g.as_str())?;
        self.groups.iter().find(|g| g.id == id)
    }

    /// Every tag with how many items carry it, the most used first.
    pub fn all_tags(&self) -> Vec<(String, usize)> {
        let mut v: Vec<(String, usize)> = Vec::new();
        for t in self.tags.iter().flat_map(|(_, t)| t.iter()) {
            match v.iter_mut().find(|(n, _)| n == t) {
                Some(e) => e.1 += 1,
                None => v.push((t.clone(), 1)),
            }
        }
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    /// What the search also looks at for an item: the person's own title, its tags and its group's name, in lower case.
    pub fn haystack(&self, key: &str) -> String {
        let mut h = String::new();
        if let Some(a) = self.alias_of(key) {
            h.push_str(a);
        }
        for t in self.tags_of(key) {
            h.push(' ');
            h.push_str(t);
        }
        if let Some(g) = self.group_of(key) {
            h.push(' ');
            h.push_str(&g.name);
        }
        h.to_lowercase()
    }
}

/// A tag as the store keeps it: control characters out, spaces made dashes, lower case, at most [`TAG_LEN`] characters.
pub fn clean_tag(t: &str) -> String {
    clean(&t.replace(',', " "), TAG_LEN).to_lowercase().replace(' ', "-")
}

/// Text on one line with its spaces tidied and no more than `max` characters.
pub fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// What a store added by address says about itself, before it is trusted: the person compares the fingerprint with the one the store's owner gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreProbe {
    pub name: String,
    pub address: String,
    /// Who signed it and how far that is trusted, in words.
    pub trust: String,
    pub entries: usize,
    pub serial: u64,
    /// The key's fingerprint, grouped for reading.
    pub fingerprint: String,
    /// The server's certificate when no public authority signs it (a LAN store): who it is for, until when and its fingerprint, as one text.
    /// Empty when the public roots check the server. The person's yes pins this together with the key.
    pub tls: String,
}

/// One publisher of the catalogs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublisherRow {
    pub id: String,
    pub name: String,
    pub trust: Trust,
    pub apps: usize,
    pub url: String,
}

/// Where a driver pack comes from on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverFrom {
    /// The built-in catalog has it: Install goes through the review.
    Catalog,
    /// A folder or a USB stick with the files.
    Folder,
    /// The manufacturer's driver file the person supplies, with its licence accepted.
    File,
    /// Information only: nothing to install.
    Info,
}

/// One row of the Drivers page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverRow {
    pub id: String,
    pub title: String,
    pub summary: String,
    /// The words of the availability and of the state.
    pub availability: String,
    pub status: String,
    pub detail: String,
    pub installed: bool,
    pub off: bool,
    pub from: DriverFrom,
    /// The catalog item that carries it, when `from` is `Catalog`: `(kind, name)`.
    pub item: Option<(String, String)>,
    /// The long explanation (Why).
    pub why: Vec<String>,
}

impl DriverRow {
    pub fn can_install(&self) -> bool {
        self.from != DriverFrom::Info && !self.installed
    }

    pub fn install_label(&self) -> &'static str {
        match self.from {
            DriverFrom::Catalog => "Install",
            DriverFrom::Folder => "Install from a folder",
            DriverFrom::File => "Install from Apple's file",
            DriverFrom::Info => "",
        }
    }
}

/// The Drivers page: the machine and the rows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DriversInfo {
    pub machine: String,
    pub rows: Vec<DriverRow>,
}

/// Work the port runs off the drawing thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreJob {
    /// Look at the catalogs again over the network.
    Refresh,
    /// Read the package of an item and make its review.
    Review { kind: String, name: String, store: String },
    /// Download and check the newer version of an installed item (the card).
    PlanUpdate { key: String },
    /// Apply the update planned last for this key.
    ApplyUpdate { key: String },
    UpdateAll,
    /// Read a store's catalog from its address and say what it is, so the person can compare its key.
    Probe { address: String },
    /// Review a package file (a `.iyp`) the person chose; `everyone` installs it for all accounts (administrators).
    ReviewFile { path: String, everyone: bool },
    /// Review the driver pack made from the files in a folder.
    ReviewDriverFolder { id: String, dir: String },
    /// Review the camera firmware extracted from the manufacturer's driver file.
    ReviewDriverFile { id: String, path: String, accepted: bool },
}

impl StoreJob {
    /// Whether stopping it half-way leaves everything as it was (a read) or could not (a change, which the port puts right or finishes on its own).
    pub fn cancellable(&self) -> bool {
        !matches!(self, StoreJob::ApplyUpdate { .. } | StoreJob::UpdateAll)
    }

    /// What the progress line says before the first answer.
    pub fn label(&self) -> &'static str {
        match self {
            StoreJob::Refresh => "Looking at the catalogs",
            StoreJob::Review { .. } | StoreJob::ReviewFile { .. } | StoreJob::ReviewDriverFolder { .. } | StoreJob::ReviewDriverFile { .. } => "Reading the package",
            StoreJob::PlanUpdate { .. } => "Downloading and checking the update",
            StoreJob::ApplyUpdate { .. } => "Updating",
            StoreJob::UpdateAll => "Updating everything that can be updated",
            StoreJob::Probe { .. } => "Reading the store's key",
        }
    }
}

/// What a finished job answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobResult {
    Text(Result<String, String>),
    Review(Result<ReviewCard, String>),
    Plan(Result<UpdateCard, String>),
    Probe(Result<StoreProbe, String>),
}

/// The running job: what it is doing now and whether Cancel is safe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobStatus {
    pub label: String,
    /// The progress line ("Reading store.example.org: 120 KB so far").
    pub line: String,
    pub can_cancel: bool,
}

/// The person's own star rating of an item and the private comment (kept on this computer, sent nowhere).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Rating {
    pub stars: u8,
    pub comment: String,
}
