//! STORE on the UI SDK, the shell's side (the Discover slice): the app's `StorePort` over the same store engine the usual Store screen uses (`store_port.rs`: the agent's
//! `StoreApi`, the person's policy, the catalogs, the review rules and the audit log), so an install made here is the same install the chat's `store_*` tools and the usual
//! screen make: the same review, the same trust checks, the same scope rules and the same audit lines. The app is the crate `iyakki-app-store`; the tile that carries it
//! is `sdk_apps::StoreSdkTile`, the person's choice under the id `store` (`display_sdk_apps_set` with app `store`); the usual screen (`store.rs` over `iyakki-tile-store`)
//! stays the default and has Installed, Publishers, Settings and Setup.
//!
//! The calls that read a remote catalog or a package run as jobs (`job_start`, `job_poll`, `job_status`, `job_cancel`): a thread of their own with a progress line and a Cancel for what only
//! reads (KI-1721), so the drawing thread never waits on the network. The same work, in the same functions (`Work`), is what the plain calls (`review`, `plan_update`, `refresh` ...) do on the
//! calling thread. A store added by address is read first (`Probe`) and added only by `pin_probe` with the key's fingerprint the person compared (KI-1722). The person's own titles, tags and
//! groups are the usual screen's file (`Org`), and the star ratings its `Ratings`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_store_model::skills::Scope;
use iyakki_store_model::store_catalog::{Fetch, Loaded, SourceKind};
use iyakki_store_model::store_core::{Item, Probe, State};
use iyakki_store_model::store_organize::Org;
use iyakki_store_model::store_ratings::Ratings;
use iyakki_store_model::store_install::{Actor, Confirm, Review};
use iyakki_store_model::store_installed::Status;
use iyakki_store_model::store_lifecycle::{find_life, Ctx, Life, RemoveOpts, UpdatePlan};
use iyakki_store_model::store_manifest::PriceModel;
use iyakki_store_model::store_trust::Level;
use iyakki_tile_store::engine::StoreEngine;
use iyakki_tile_store::port::StorePort as TileStorePort;
use iyakki_ui_sdk::store::{CatalogItem, DataSnapshot, DriverFrom, DriverRow, DriversInfo, InstStatus, InstalledItem, JobResult, JobStatus, OrgGroup, PublisherRow, Rating, RemoveCard, ReviewCard, Standing, StoreJob, StoreOrg, StorePort, StoreProbe, StoreSettings, StoreSource, Trust, UpdateCard};

use super::store_port::CxPort;
use super::AppCx;

/// The largest licence file read (a licence is a few hundred bytes).
const LICENCE_MAX: u64 = 16 * 1024;

/// How many of the newest items are marked New (the usual Discover page shows four).
const NEWEST: usize = 4;

pub struct CoreStorePort {
    cx: AppCx,
    engine: Arc<dyn StoreEngine>,
    fetch: Arc<dyn Fetch>,
    /// What the last `items` call read: the review and the removal look the item up here.
    items: Vec<Item>,
    loaded: Vec<Loaded>,
    known: Vec<(String, String)>,
    /// The review the person is looking at (the install uses exactly this one).
    last: Option<Review>,
    /// The update card the person is looking at (the update applies exactly this one).
    plan: Option<UpdatePlan>,
    /// The key check the person is looking at (only this one is pinned, only with its fingerprint).
    probe: Option<Probe>,
    /// The job that runs on its own thread.
    job: Option<JobHandle>,
    /// Run the jobs on the calling thread (the tests).
    inline: bool,
}

/// What a job's thread answers.
enum Out {
    Review(Result<Review, String>),
    Plan(Result<UpdatePlan, String>),
    Text(Result<String, String>),
    Probe(Result<Probe, String>),
}

/// A job under way: what it is, where its answer goes, the progress line and the flag that stops a read.
struct JobHandle {
    job: StoreJob,
    slot: Arc<Mutex<Option<Out>>>,
    line: Arc<Mutex<String>>,
    cancel: Arc<AtomicBool>,
}

/// The catalog reader a job uses: it keeps a progress line (the address being read and how much came so far) and stops before the next read once the person pressed Cancel. A read that is
/// already under way finishes (the network read has no way to be cut in the middle) and its answer is dropped.
struct Watched {
    inner: Arc<dyn Fetch>,
    line: Arc<Mutex<String>>,
    cancel: Arc<AtomicBool>,
    bytes: std::sync::atomic::AtomicU64,
}

impl Fetch for Watched {
    fn get(&self, url: &str, max: usize) -> Result<Vec<u8>, String> {
        let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_string();
        if self.cancel.load(Ordering::SeqCst) {
            return Err("Cancelled.".into());
        }
        if let Ok(mut l) = self.line.lock() {
            *l = format!("Reading {host}");
        }
        let r = self.inner.get(url, max);
        if let Ok(b) = &r {
            let total = self.bytes.fetch_add(b.len() as u64, Ordering::SeqCst) + b.len() as u64;
            if let Ok(mut l) = self.line.lock() {
                *l = format!("Read {host}: {} so far", size_words(total));
            }
        }
        r
    }
}

/// The store work that does not touch the port's own state, so a job's thread can do it: everything it needs is cloned in.
#[derive(Clone)]
struct Work {
    engine: Arc<dyn StoreEngine>,
    fetch: Arc<dyn Fetch>,
    policy: iyakki_sec::policy::Policy,
    user: String,
    actor: Actor,
    audit: Arc<dyn iyakki_agent_api::AuditApi>,
    facts: Arc<dyn iyakki_tile_store::facts::StoreFacts>,
}

impl Work {
    fn audit(&self) -> impl Fn(&str, &str) + '_ {
        move |a, d| self.audit.record(&self.user, a, d)
    }

    /// The same look as the Check button of the usual screen: the catalogs, the command-line tools' newest versions and (for an administrator) the kept update check.
    fn refresh(&self) -> Result<String, String> {
        let r = self.engine.refresh(self.fetch.as_ref());
        self.engine.check_cli_latest();
        if self.policy.manage_settings {
            let (settings, running, variant) = self.facts.update_check_inputs();
            self.engine.update_check_run(&self.policy, &self.user, self.fetch.as_ref(), &settings, &running, &variant);
        }
        let updates = self.engine.lifecycle(&self.policy, &self.user, &self.engine.local_catalogs(), &Default::default()).iter().filter(|l| l.has_update()).count();
        let mut m = if r.errors.is_empty() { "Catalogs are up to date.".to_string() } else { format!("Could not reach {}: {}", r.errors[0].0, r.errors[0].1) };
        if updates > 0 {
            m.push_str(&format!(" {updates} update{} available.", if updates == 1 { "" } else { "s" }));
        }
        for n in r.notes.iter().chain(r.disabled.iter()) {
            m.push(' ');
            m.push_str(n);
        }
        self.audit.record(&self.user, "store.check", &format!("{} catalogs", r.loaded.len()));
        if r.errors.is_empty() {
            Ok(m)
        } else {
            Err(m)
        }
    }

    fn review(&self, item: &Item, loaded: &[Loaded], scope: Scope, known: &[(String, String)]) -> Result<Review, String> {
        self.engine.review_item(&self.actor, item, loaded, self.fetch.as_ref(), scope, known)
    }

    fn plan(&self, life: &Life, loaded: &[Loaded]) -> Result<UpdatePlan, String> {
        self.engine.plan_update(&self.actor, life, loaded, self.fetch.as_ref()).map_err(|e| e.to_string())
    }

    fn apply(&self, plan: &UpdatePlan) -> Result<String, String> {
        let audit = self.audit();
        self.engine.apply_update(&self.actor, plan, Confirm::all(), &audit).map_err(|e| e.to_string())
    }

    fn update_all(&self) -> String {
        let loaded = self.engine.local_catalogs();
        let audit = self.audit();
        let rep = self.engine.update_all(&self.policy, &self.user, &loaded, self.fetch.as_ref(), &audit, &mut |_| {});
        rep.summary().trim().to_string()
    }
}

/// A byte count in words for the progress line ("120 KB", "1.5 MB").
fn size_words(n: u64) -> String {
    const KB: u64 = 1024;
    if n >= KB * KB {
        format!("{:.1} MB", n as f64 / (KB * KB) as f64)
    } else {
        format!("{} KB", n.div_ceil(KB).max(1))
    }
}

/// The card the person reads before an update (the plan shown is the one applied).
fn update_card(key: &str, plan: &UpdatePlan) -> UpdateCard {
    UpdateCard {
        key: key.to_string(),
        title: plan.title.clone(),
        from: plan.from.clone(),
        to: plan.to.clone(),
        changelog: plan.changelog.clone(),
        added: plan.added.iter().map(|p| p.words.clone()).collect(),
        removed: plan.removed.clone(),
        warnings: plan.warnings.clone(),
        from_other: plan.from_other.clone(),
    }
}

fn probe_view(p: &Probe) -> StoreProbe {
    // the fingerprint in groups of four for reading aloud and comparing
    let fp: Vec<String> = p.fingerprint.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>().chunks(4).map(|c| c.iter().collect()).collect();
    StoreProbe { name: p.name.clone(), address: p.url.clone(), trust: p.trust.clone(), entries: p.entries, serial: p.serial, fingerprint: fp.join(" "), tls: p.tls.as_ref().map(|t| t.card_line()).unwrap_or_default() }
}

impl CoreStorePort {
    pub fn new(cx: &AppCx) -> CoreStorePort {
        let port = CxPort(cx);
        let engine = port.engine();
        let fetch = port.fetch();
        // as the usual screen does when it opens: a withdrawn app is turned off and an update that was cut off is put right before anything is shown
        let off = engine.enforce_revocations();
        let mended = engine.recover();
        for line in off.iter().chain(mended.iter()) {
            log::info!("store: {line}");
        }
        CoreStorePort { cx: cx.clone(), engine, fetch, items: Vec::new(), loaded: Vec::new(), known: Vec::new(), last: None, plan: None, probe: None, job: None, inline: cfg!(any(test, feature = "testing")) }
    }

    /// The store work with this reader (a job's own, or the plain one).
    fn work(&self, fetch: Arc<dyn Fetch>) -> Work {
        Work { engine: self.engine.clone(), fetch, policy: self.cx.session.policy.clone(), user: self.user(), actor: self.actor(), audit: self.cx.audit.clone(), facts: CxPort(&self.cx).facts() }
    }

    /// The person's arrangement file, read fresh (the usual screen or the chat may have changed it).
    fn org_file(&self) -> Org {
        Org::load(self.engine.dir(), &self.user())
    }

    /// A key the arrangement and the ratings may name: an installed item or one a catalog lists.
    fn known_key(&self, key: &str) -> bool {
        self.items.iter().any(|i| iyakki_store_model::store_organize::item_key(&i.entry.kind, &i.entry.name) == key) || self.lives().iter().any(|l| iyakki_store_model::store_organize::item_key(&l.entry.kind, &l.entry.name) == key)
    }

    /// A file the person may read, up to `max` bytes.
    fn read_file(&self, path: &str, max: u64) -> Result<Vec<u8>, String> {
        let p = std::path::PathBuf::from(path.trim());
        TileStorePort::check_read(&CxPort(&self.cx), &p)?;
        match std::fs::metadata(&p) {
            Ok(m) if m.is_file() && m.len() <= max => std::fs::read(&p).map_err(|e| e.to_string()),
            Ok(m) if m.is_file() => Err(format!("that file is bigger than {} KiB", max / 1024)),
            Ok(_) => Err("that is not a file".into()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Add the licence a text holds: checked offline (signature, issuer, device, account, expiry, revocation) and kept only when good.
    fn add_licence_text(&mut self, text: &str) -> Result<String, String> {
        let actor = self.actor();
        let items = self.engine.items(&actor, &self.engine.local_catalogs());
        let tok = self.engine.add_license(&actor, text, &|app| items.iter().filter(|i| i.entry.name == app && !i.entry.signer.is_empty()).map(|i| i.entry.signer.clone()).collect())?;
        self.audit("store.license", &tok.app);
        Ok(format!("Licence added for {} ({}).", tok.app, tok.describe()))
    }

    fn need_known(&self, key: &str) -> Result<(), String> {
        if self.known_key(key) {
            Ok(())
        } else {
            Err("That item is not in the catalogs or installed.".into())
        }
    }

    fn save_org(&self, o: &Org) -> Result<(), String> {
        o.save().map_err(|e| format!("Could not save your arrangement: {e}"))
    }

    fn user(&self) -> String {
        self.cx.session.user.clone()
    }

    /// The signed-in person's home folder, where the app roots live (F-SDK-9102): the same folder Settings, Backup reads.
    fn person_home(&self) -> std::path::PathBuf {
        crate::apps::settings::account_port::BackupPort::backup_home(&self.cx)
    }

    fn actor(&self) -> Actor {
        Actor::from_policy(&self.cx.session.user, &self.cx.session.policy)
    }

    /// What is installed now, read fresh (a change made by the chat or the usual screen is seen).
    fn lives(&self) -> Vec<Life> {
        self.engine.lifecycle(&self.cx.session.policy, &self.cx.session.user, &self.engine.local_catalogs(), &Ctx::default())
    }

    fn life(&self, key: &str) -> Result<Life, String> {
        find_life(&self.lives(), key).cloned()
    }

    /// One audit line for the signed-in person.
    fn audit(&self, action: &str, detail: &str) {
        self.cx.audit.record(&self.cx.session.user, action, detail);
    }

    fn need_admin(&self) -> Result<(), String> {
        if self.cx.session.policy.manage_settings {
            Ok(())
        } else {
            Err("Only administrators can change the store's settings.".into())
        }
    }

    fn find(&self, kind: &str, name: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.entry.kind == kind && i.entry.name == name)
    }

    /// Where a new install goes: for everyone only what the person's role allows and a server always, else for them.
    fn target_scope(&self, kind: &str) -> Scope {
        let a = self.actor();
        if kind == "mcp" || !a.can_own {
            Scope::Shared
        } else {
            Scope::User(a.user)
        }
    }

    /// Where an installed item lives: the person's own, else the shared one.
    fn scope_of_installed(&self, kind: &str, name: &str) -> Scope {
        let me = Scope::User(self.user());
        if self.engine.installed_version(kind, name, &me).is_some() || self.engine.is_disabled(kind, name, &me) {
            me
        } else {
            Scope::Shared
        }
    }
}

fn trust_of(l: Level) -> Trust {
    match l {
        Level::Official => Trust::Official,
        Level::Verified => Trust::Verified,
        Level::Trusted => Trust::Trusted,
        Level::Community => Trust::Community,
        Level::Unsigned => Trust::Unsigned,
        Level::Developer => Trust::Developer,
        Level::Revoked => Trust::Revoked,
    }
}

fn standing_of(s: &State) -> Standing {
    match s {
        State::Available => Standing::Available,
        State::Installed => Standing::Installed,
        State::Update(v) => Standing::Update(v.clone()),
        State::Disabled => Standing::Disabled,
        State::Locked => Standing::Locked,
        State::Demo => Standing::Demo,
        State::Link(t) => Standing::Link(t.clone()),
        State::Revoked => Standing::Revoked,
    }
}

/// An item of the store model in the SDK's plain words; `permissions` is what the catalog says in words, `new` whether it is among the newest.
fn catalog_item(it: &Item, permissions: Vec<String>, new: bool) -> CatalogItem {
    let m = &it.entry.meta;
    let p = &m.pricing;
    CatalogItem {
        kind: it.entry.kind.clone(),
        name: it.entry.name.clone(),
        title: it.title().to_string(),
        summary: m.summary.clone(),
        description: m.description.clone(),
        publisher: m.publisher.name.clone(),
        source: it.source.clone(),
        source_name: it.source_name.clone(),
        price: p.label(),
        free: !p.model.needs_licence() && p.model != PriceModel::Paid,
        trust: trust_of(it.verdict.level),
        standing: standing_of(&it.state),
        version: it.entry.version.clone(),
        size: it.entry.size,
        license: it.entry.license.clone(),
        featured: it.entry.featured,
        new,
        categories: m.categories.clone(),
        permissions,
        changelog: m.changelog.clone(),
        expired: !it.installable && matches!(it.state, State::Available | State::Update(_) | State::Disabled),
    }
}

/// The card lines of one bundle member: its name, then its own access lines.
fn member_asks(m: &iyakki_store_model::store_bundle::MemberCard) -> Vec<(String, bool)> {
    let mut asks = vec![(format!("Also brings {} ({})", m.name(), m.kind), false)];
    asks.extend(m.left_out_words().map(|w| (w, false)));
    asks.extend(m.lines.iter().map(|l| (l.words.clone(), l.hard_ask)));
    asks
}

/// A review of the store model in the SDK's plain words (the same lines the usual screen's review draws).
fn review_card(r: &Review) -> ReviewCard {
    let mut vouches = vec![r.verdict.label.clone()];
    vouches.extend(r.verdict.chain.iter().cloned());
    let checks = r.steps.iter().map(|s| (s.ok, if s.note.is_empty() { s.label.clone() } else { format!("{}: {}", s.label, s.note) })).collect();
    let mut asks: Vec<(String, bool)> = r.permissions.iter().map(|p| (p.words.clone(), p.sensitive)).collect();
    asks.extend(r.core_lines.iter().map(|l| (l.words.clone(), l.hard_ask)));
    for m in &r.members {
        asks.extend(member_asks(m));
    }
    let warnings = r.warnings.clone();
    ReviewCard {
        kind: r.kind.clone(),
        name: r.name.clone(),
        title: if r.title.is_empty() { r.name.clone() } else { r.title.clone() },
        sub: iyakki_tile_store::store::manage::review_sub(r),
        trust: trust_of(r.verdict.level),
        vouches,
        checks,
        asks,
        warnings,
        preview: r.preview.clone(),
        refusal: r.refusal.clone(),
        locked: r.locked,
        replaces: r.installed.clone(),
    }
}

fn installed_item(l: &Life) -> InstalledItem {
    let e = &l.entry;
    InstalledItem {
        key: e.key.clone(),
        kind: e.kind.clone(),
        name: e.name.clone(),
        title: e.title.clone(),
        type_label: e.ty.chip().to_string(),
        version: e.version.clone(),
        status: match &e.status {
            Status::On => InstStatus::On,
            Status::Off => InstStatus::Off,
            Status::Update(v) => InstStatus::Update(v.clone()),
            Status::Revoked => InstStatus::Revoked,
        },
        check: l.check.label(),
        publisher: e.publisher.clone(),
        summary: e.summary.clone(),
        size: e.size,
        shared: matches!(e.scope, Scope::Shared),
        pinned: l.pinned.as_ref().map(|p| p.version.clone()),
        previous: l.previous.clone(),
        latest: l.latest.clone(),
        changelog: l.changelog.clone(),
        builtin: l.builtin,
        removable: e.removable,
        can_toggle: e.can_toggle,
        can_pin: l.can_pin(),
        can_update: l.can_update(),
        open: e.open.as_ref().map(|o| (o.tile.clone(), o.item.clone())),
        categories: e.categories.clone(),
        source: e.source.clone(),
    }
}

impl StorePort for CoreStorePort {
    fn catalog_on(&mut self) -> bool {
        self.engine.catalog_visible()
    }

    fn stores(&mut self) -> Vec<(String, String)> {
        let loaded = self.engine.local_catalogs();
        if loaded.len() < 2 {
            return Vec::new();
        }
        loaded.iter().map(|l| (l.source.clone(), l.name.clone())).collect()
    }

    fn items(&mut self, store: &str) -> Vec<CatalogItem> {
        let actor = self.actor();
        self.loaded = self.engine.local_catalogs();
        let all = self.engine.items(&actor, &self.loaded);
        self.known = self.engine.known_names(&all);
        let items = if store.is_empty() {
            all
        } else {
            let only: Vec<Loaded> = self.loaded.iter().filter(|l| l.source == store).cloned().collect();
            let mut v = self.engine.items(&actor, &only);
            v.retain(|i| i.source_name != "installed");
            v
        };
        let newest: Vec<(String, String)> = iyakki_store_model::store_core::newest(&items, NEWEST).into_iter().map(|i| (i.entry.kind.clone(), i.entry.name.clone())).collect();
        let user = self.user();
        let facts = CxPort(&self.cx).facts();
        let out = items
            .iter()
            .map(|it| {
                let words = it.entry.meta.permissions.iter().filter_map(|p| facts.permission_words(p, &user)).collect();
                catalog_item(it, words, newest.iter().any(|(k, n)| *k == it.entry.kind && *n == it.entry.name))
            })
            .collect();
        self.items = items;
        out
    }

    fn review(&mut self, kind: &str, name: &str, _store: &str) -> Result<ReviewCard, String> {
        let Some(item) = self.find(kind, name).cloned() else { return Err("That item is not in the catalogs any more.".into()) };
        if item.entry.demo {
            return Err("This is a made-up example: it cannot be installed, and nothing is sold here.".into());
        }
        if !item.installable {
            return Err("The catalog this came from has expired. Check for updates to load a newer one.".into());
        }
        let updating = matches!(item.state, State::Update(_));
        let scope = if updating {
            self.scope_of_installed(kind, name)
        } else if item.entry.meta.ext_kind == "driver" {
            Scope::Shared
        } else {
            self.target_scope(kind)
        };
        let r = self.work(self.fetch.clone()).review(&item, &self.loaded, scope, &self.known)?;
        let card = review_card(&r);
        self.last = Some(r);
        Ok(card)
    }

    fn install(&mut self, kind: &str, name: &str) -> Result<String, String> {
        let Some(r) = self.last.take() else { return Err("Review it first: nothing is installed without the review.".into()) };
        if r.kind != kind || r.name != name {
            return Err("That is not the item that was reviewed. Review it first.".into());
        }
        let rec = self.engine.install(&self.actor(), &r, Confirm::all()).map_err(|e| e.to_string())?;
        self.cx.audit.record(&self.cx.session.user, "store.install", &format!("{} {} {} ({}, {})", rec.kind, rec.name, rec.version, rec.level, rec.scope));
        if let Some(detail) = self.engine.approval_audit(&rec.key(), &rec.version) {
            self.cx.audit.record(&self.cx.session.user, "store.approve", &detail);
        }
        Ok(format!("Installed {} {}.", rec.title, rec.version))
    }

    fn remove(&mut self, kind: &str, name: &str) -> Result<String, String> {
        let title = self.find(kind, name).map_or_else(|| name.to_string(), |i| i.title().to_string());
        let scope = self.scope_of_installed(kind, name);
        // the engine's remove of something that is not there is a no-op: say so instead of "Removed"
        if self.engine.installed_version(kind, name, &scope).is_none() && !self.engine.is_disabled(kind, name, &scope) {
            return Err(format!("{title} is not installed."));
        }
        self.engine.remove(&self.actor(), kind, name, &scope)?;
        self.cx.audit.record(&self.cx.session.user, "store.remove", &format!("{kind} {name}"));
        Ok(format!("Removed {title}."))
    }

    fn refresh(&mut self) -> Result<String, String> {
        self.work(self.fetch.clone()).refresh()
    }

    fn installed(&mut self) -> Vec<InstalledItem> {
        self.lives().iter().map(installed_item).collect()
    }

    fn plan_update(&mut self, key: &str) -> Result<UpdateCard, String> {
        let life = self.life(key)?;
        if life.entry.ty == iyakki_store_model::store_installed::Type::Driver {
            return Err("Driver packs change the whole machine: update them from the Drivers chip on the usual Store screen.".into());
        }
        if let Some(p) = &life.pinned {
            return Err(format!("{} is pinned at {}. Unpin it first.", life.entry.title, p.version));
        }
        if !life.has_update() && life.entry.ty != iyakki_store_model::store_installed::Type::Cli {
            return Err(format!("{}: {} {}", life.entry.title, life.check.label(), life.check.note()).trim().to_string());
        }
        self.plan = None;
        let loaded = self.engine.local_catalogs();
        let plan = self.work(self.fetch.clone()).plan(&life, &loaded)?;
        let card = update_card(key, &plan);
        self.plan = Some(plan);
        Ok(card)
    }

    fn apply_update(&mut self, key: &str) -> Result<String, String> {
        let Some(plan) = self.plan.take() else { return Err("Look at what the update does first: nothing is updated without the card.".into()) };
        if self.life(key).map(|l| l.entry.key) != Ok(plan.key.clone()) {
            return Err("That is not the update that was shown. Look at it first.".into());
        }
        self.work(self.fetch.clone()).apply(&plan)
    }

    fn update_all_preview(&mut self) -> Vec<(String, String, bool)> {
        self.engine.update_all_preview(&self.lives())
    }

    fn update_all(&mut self) -> Result<String, String> {
        Ok(self.work(self.fetch.clone()).update_all())
    }

    fn rollback(&mut self, key: &str) -> Result<String, String> {
        let life = self.life(key)?;
        if !life.can_rollback() {
            return Err(format!("{} has no earlier version kept to go back to.", life.entry.title));
        }
        let audit = |a: &str, d: &str| self.cx.audit.record(&self.cx.session.user, a, d);
        self.engine.rollback(&self.actor(), &life, &audit).map_err(|e| e.to_string())
    }

    fn set_pinned(&mut self, key: &str, on: bool) -> Result<String, String> {
        let life = self.life(key)?;
        if on {
            if !life.can_pin() {
                return Err(format!("{} has nothing to update, so there is nothing to pin.", life.entry.title));
            }
            self.engine.pin(&life.entry.key, &life.entry.version)?;
            self.audit("store.pin", &life.entry.key);
            Ok(format!("{} is pinned at {}: updates skip it until you unpin it.", life.entry.title, life.entry.version))
        } else {
            self.engine.unpin(&life.entry.key)?;
            self.audit("store.unpin", &life.entry.key);
            Ok(format!("{} can be updated again.", life.entry.title))
        }
    }

    fn set_enabled(&mut self, key: &str, on: bool) -> Result<String, String> {
        let life = self.life(key)?;
        let off = matches!(life.entry.status, Status::Off);
        if on != off {
            return Err(format!("{} is {} already.", life.entry.title, if on { "on" } else { "off" }));
        }
        let m = self.engine.toggle_installed(&self.cx.session.policy, &self.cx.session.user, &life.entry)?;
        self.audit("store.toggle", &life.entry.name);
        Ok(m)
    }

    fn data_snapshots(&mut self, key: &str) -> Result<Vec<DataSnapshot>, String> {
        let life = self.life(key)?;
        Ok(self.engine.data_snapshots(&life).into_iter().map(|(id, taken, files, bytes)| DataSnapshot { id, taken, files, bytes }).collect())
    }

    fn restore_data(&mut self, key: &str, snapshot: &str) -> Result<String, String> {
        let life = self.life(key)?;
        let audit = |a: &str, d: &str| self.cx.audit.record(&self.cx.session.user, a, d);
        self.engine.restore_data(&self.actor(), &life, snapshot, &audit)
    }

    fn plan_remove(&mut self, key: &str) -> Result<RemoveCard, String> {
        let lives = self.lives();
        let life = find_life(&lives, key)?.clone();
        let plan = self.engine.plan_remove(&self.cx.session.user, &lives, &life);
        Ok(RemoveCard { key: key.to_string(), title: plan.title.clone(), removes: plan.removes.clone(), data: plan.data.clone(), vault: plan.vault.clone(), dependents: plan.dependents.clone(), note: plan.vault_note.clone() })
    }

    fn remove_installed(&mut self, key: &str, delete_data: bool, typed: &str) -> Result<String, String> {
        let lives = self.lives();
        let life = find_life(&lives, key)?.clone();
        if delete_data && typed != life.entry.name {
            return Err("To delete its data, type the item's name exactly.".into());
        }
        let opts = RemoveOpts { delete_data, typed: typed.to_string(), ack_dependents: true };
        let audit = |a: &str, d: &str| self.cx.audit.record(&self.cx.session.user, a, d);
        let said = self.engine.remove_item(&self.cx.session.policy, &self.cx.session.user, &lives, &life, &opts, &audit).map_err(|e| e.to_string())?;
        // F-SDK-9102: the app's root folder follows the choice (kept in the retention list, or deleted on the typed name)
        let more = super::store_sdk_roots::after_remove(&self.person_home(), &life.entry.name, delete_data, typed);
        Ok(format!("{said}{more}"))
    }

    fn export_data(&mut self, key: &str) -> Result<String, String> {
        let lives = self.lives();
        let life = find_life(&lives, key)?.clone();
        let said = super::store_sdk_roots::export(&self.person_home(), &life.entry.name)?;
        self.audit("appdata.export", &life.entry.name);
        Ok(said)
    }

    fn settings(&mut self) -> StoreSettings {
        use iyakki_store_model::store_revocation::Freshness;
        let cfg = self.engine.config();
        let revs = self.engine.revocations();
        let facts = CxPort(&self.cx).facts();
        StoreSettings {
            admin: self.cx.session.policy.manage_settings,
            catalog_switch: cfg.catalog_enabled,
            catalog_shown: cfg.catalog_visible(),
            sources: cfg.sources.iter().map(|c| StoreSource { id: c.id.clone(), name: c.name.clone(), location: c.location.clone(), folder: c.kind == SourceKind::Folder, enabled: c.enabled, pinned: !c.pin.is_empty() }).collect(),
            daily_check: facts.update_check_daily().unwrap_or(false),
            trusted_keys: TileStorePort::trusted_keys(&CxPort(&self.cx)),
            release_keys: self.engine.roots().list().iter().map(|r| r.id.clone()).collect(),
            revocation: match revs.freshness(self.engine.now()) {
                Freshness::Missing => "none loaded yet".to_string(),
                Freshness::Fresh => format!("number {}, recent", revs.serial()),
                Freshness::Old(d) => format!("number {}, {d} days old", revs.serial()),
            },
            publish_target: cfg.publish_target.clone(),
            official_address: self.engine.official_store_url().unwrap_or("").to_string(),
            private_status: iyakki_store_model::store_private::status_text(&facts.private_store(&self.user())),
            licence_waiting: facts.pending_licence(&self.user(), iyakki_store_model::store_licencelink::PENDING_APP, iyakki_store_model::store_licencelink::PENDING_KEY).is_some(),
        }
    }

    fn add_catalog(&mut self, name: &str, location: &str, folder: bool) -> Result<String, String> {
        if !folder {
            // KI-1722: an address is read first and its key's fingerprint compared (`Probe`, then `pin_probe`); it is never added as a plain address
            return Err("A catalog by web address is read first and its key fingerprint is compared before it is added: use the key check.".into());
        }
        self.engine.add_source(&self.actor(), name, if folder { SourceKind::Folder } else { SourceKind::Url }, location)?;
        self.audit("store.source_add", location);
        Ok(format!("Added {}.", if name.trim().is_empty() { location } else { name.trim() }))
    }

    fn toggle_catalog(&mut self, id: &str) -> Result<bool, String> {
        let on = self.engine.toggle_source(&self.actor(), id)?;
        self.audit("store.source_toggle", &format!("{id} {}", if on { "on" } else { "off" }));
        Ok(on)
    }

    fn remove_catalog(&mut self, id: &str) -> Result<String, String> {
        let name = self.engine.config().sources.iter().find(|c| c.id == id).map_or_else(|| id.to_string(), |c| c.name.clone());
        self.engine.remove_source(&self.actor(), id)?;
        self.audit("store.source_remove", id);
        Ok(format!("Removed {name}."))
    }

    fn set_catalog_shown(&mut self, on: bool) -> Result<String, String> {
        self.engine.set_catalog_enabled(&self.actor(), on)?;
        self.audit("store.catalog_shown", if on { "on" } else { "off" });
        Ok(if on {
            "The catalog is shown: Discover and Publishers are back.".into()
        } else if self.engine.config().catalog_visible() {
            "The catalog switch is off, but a catalog is added, so it stays visible.".into()
        } else {
            "The catalog is hidden: the store shows what is installed.".into()
        })
    }

    fn set_daily_check(&mut self, on: bool) -> Result<String, String> {
        self.need_admin()?;
        if !CxPort(&self.cx).facts().set_update_check_daily(on) {
            return Err("Could not save the setting; try again.".into());
        }
        self.audit("settings.update_check", if on { "mode=Daily (store)" } else { "mode=Manual (store)" });
        Ok(if on { "Updates are looked for once a day, only at the stores and update list address you added. You get one notice when something is new.".into() } else { "No automatic checks. Nothing is fetched unless you ask.".into() })
    }

    fn trust_key(&mut self, key: &str, label: &str) -> Result<String, String> {
        self.engine.trust_key(&self.actor(), key.trim(), label.trim())?;
        self.audit("store.trust_key", label.trim());
        Ok("Publisher key trusted. Packages signed by it show as Trusted.".into())
    }

    fn add_licence(&mut self, path: &str) -> Result<String, String> {
        let bytes = self.read_file(path, LICENCE_MAX)?;
        let text = String::from_utf8(bytes).map_err(|_| "that file is not text".to_string())?;
        self.add_licence_text(&text)
    }

    // ---- the person's own arrangement (the usual screen's file, so both see the same)

    fn org(&mut self) -> StoreOrg {
        let o = self.org_file();
        StoreOrg {
            groups: o.groups.iter().map(|g| OrgGroup { id: g.id.clone(), name: g.name.clone(), colour: g.colour, collapsed: g.collapsed }).collect(),
            tags: o.tags.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            alias: o.alias.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            assign: o.assign.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            view: if o.view == "flat" { String::new() } else { o.view.clone() },
            order: o.order.iter().map(|(g, v)| (g.clone(), v.clone())).collect(),
        }
    }

    fn set_title(&mut self, key: &str, title: &str) -> Result<String, String> {
        self.need_known(key)?;
        let mut o = self.org_file();
        let t = title.trim();
        o.set_alias(key, Some(t))?;
        self.save_org(&o)?;
        Ok(if t.is_empty() { "The title is the real one again.".to_string() } else { format!("Called “{t}” here. Only you see this title.") })
    }

    fn set_tags(&mut self, key: &str, tags: &str) -> Result<String, String> {
        self.need_known(key)?;
        let mut o = self.org_file();
        let list: Vec<String> = tags.split(',').map(str::to_string).collect();
        o.set_tags(key, &list)?;
        self.save_org(&o)?;
        let n = o.tags_of(key).len();
        Ok(if n == 0 { "The tags are gone.".to_string() } else { format!("{n} tag{} kept.", if n == 1 { "" } else { "s" }) })
    }

    fn create_group(&mut self, name: &str) -> Result<String, String> {
        let mut o = self.org_file();
        let colour = (o.groups.len() % iyakki_store_model::store_organize::COLOURS.len()) as u8;
        o.create_group(name, colour)?;
        self.save_org(&o)?;
        Ok(format!("Group “{}” made.", name.trim()))
    }

    fn rename_group(&mut self, id: &str, name: &str) -> Result<String, String> {
        let mut o = self.org_file();
        o.rename_group(id, name)?;
        self.save_org(&o)?;
        Ok(format!("The group is called “{}”.", o.group(id).map_or("", |g| g.name.as_str())))
    }

    fn delete_group(&mut self, id: &str) -> Result<String, String> {
        let mut o = self.org_file();
        let name = o.group(id).map(|g| g.name.clone()).unwrap_or_default();
        let n = o.delete_group(id)?;
        self.save_org(&o)?;
        Ok(format!("Group “{name}” deleted; {n} item{} ungrouped.", if n == 1 { " is" } else { "s are" }))
    }

    fn toggle_group(&mut self, id: &str) -> Result<bool, String> {
        let mut o = self.org_file();
        o.group(id).ok_or("There is no such group.")?;
        o.toggle_collapsed(id);
        self.save_org(&o)?;
        Ok(o.group(id).is_some_and(|g| g.collapsed))
    }

    fn recolour_group(&mut self, id: &str) -> Result<String, String> {
        let mut o = self.org_file();
        o.group(id).ok_or("There is no such group.")?;
        o.next_colour(id);
        self.save_org(&o)?;
        Ok("The group has a new colour.".into())
    }

    fn move_item(&mut self, key: &str, group: &str) -> Result<String, String> {
        self.need_known(key)?;
        let mut o = self.org_file();
        o.move_item(key, (!group.is_empty()).then_some(group), None)?;
        self.save_org(&o)?;
        Ok(match o.group(group) {
            Some(g) => format!("Moved to “{}”.", g.name),
            None => "It is in no group now.".to_string(),
        })
    }

    fn place_item(&mut self, key: &str, group: &str, before: &str) -> Result<String, String> {
        self.need_known(key)?;
        let mut o = self.org_file();
        o.move_item(key, (!group.is_empty()).then_some(group), (!before.is_empty()).then_some(before))?;
        self.save_org(&o)?;
        Ok(match o.group(group) {
            Some(g) => format!("Put in “{}”.", g.name),
            None => "Put in Ungrouped.".to_string(),
        })
    }

    fn nudge_item(&mut self, key: &str, visible: &[String], delta: i32) -> Result<String, String> {
        self.need_known(key)?;
        let mut o = self.org_file();
        o.nudge_item(key, visible, delta)?;
        self.save_org(&o)?;
        Ok(if delta < 0 { "Moved up.".to_string() } else { "Moved down.".to_string() })
    }

    fn set_org_view(&mut self, view: &str) -> Result<String, String> {
        if !["", "flat", "groups", "category", "kind", "source"].contains(&view) {
            return Err("The list can be flat or grouped by your groups, category, kind or catalog.".into());
        }
        let mut o = self.org_file();
        o.view = if view == "flat" { String::new() } else { view.to_string() };
        self.save_org(&o)?;
        Ok("The list is arranged.".into())
    }

    fn store_choice(&mut self) -> String {
        self.org_file().store
    }

    fn set_store_choice(&mut self, id: &str) {
        let mut o = self.org_file();
        if o.store != id {
            o.store = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
            if let Err(e) = self.save_org(&o) {
                log::warn!("store: {e}");
            }
        }
    }

    fn rating(&mut self, key: &str) -> Option<Rating> {
        Ratings::load(self.engine.dir(), &self.user()).get(key).map(|r| Rating { stars: r.stars, comment: r.comment.clone() })
    }

    fn set_rating(&mut self, key: &str, stars: u8, comment: &str) -> Result<String, String> {
        self.need_known(key)?;
        let version = self.items.iter().find(|i| iyakki_store_model::store_organize::item_key(&i.entry.kind, &i.entry.name) == key).map(|i| i.entry.version.clone()).unwrap_or_default();
        let mut r = Ratings::load(self.engine.dir(), &self.user());
        r.set_comment(key, comment, &version)?;
        r.set_stars(key, stars, &version)?;
        Ok("Your rating is kept on this computer. It reaches nobody.".into())
    }

    fn forget_rating(&mut self, key: &str) -> Result<String, String> {
        let mut r = Ratings::load(self.engine.dir(), &self.user());
        r.forget(key)?;
        Ok("Your rating is forgotten.".into())
    }

    // ---- jobs

    fn job_start(&mut self, job: StoreJob) -> Result<(), String> {
        if self.job.is_some() {
            return Err("Wait for the current job to finish.".into());
        }
        let line = Arc::new(Mutex::new(String::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        let watched: Arc<dyn Fetch> = Arc::new(Watched { inner: self.fetch.clone(), line: line.clone(), cancel: cancel.clone(), bytes: Default::default() });
        let work = self.work(watched);
        let slot: Arc<Mutex<Option<Out>>> = Arc::new(Mutex::new(None));
        // what is read or checked here is quick and local: the rules that refuse in words come first, then the slow part runs on the thread
        let task: Box<dyn FnOnce() -> Out + Send> = match job.clone() {
            StoreJob::Refresh => Box::new(move || Out::Text(work.refresh())),
            StoreJob::Review { kind, name, .. } => {
                let Some(item) = self.find(&kind, &name).cloned() else { return Err("That item is not in the catalogs any more.".into()) };
                if item.entry.demo {
                    return Err("This is a made-up example: it cannot be installed, and nothing is sold here.".into());
                }
                if !item.installable {
                    return Err("The catalog this came from has expired. Check for updates to load a newer one.".into());
                }
                let updating = matches!(item.state, State::Update(_));
                let scope = if updating {
                    self.scope_of_installed(&kind, &name)
                } else if item.entry.meta.ext_kind == "driver" {
                    Scope::Shared
                } else {
                    self.target_scope(&kind)
                };
                let (loaded, known) = (self.loaded.clone(), self.known.clone());
                Box::new(move || Out::Review(work.review(&item, &loaded, scope, &known)))
            }
            StoreJob::PlanUpdate { key } => {
                let life = self.life(&key)?;
                if life.entry.ty == iyakki_store_model::store_installed::Type::Driver {
                    return Err("Driver packs change the whole machine: update them from the Drivers page.".into());
                }
                if let Some(p) = &life.pinned {
                    return Err(format!("{} is pinned at {}. Unpin it first.", life.entry.title, p.version));
                }
                if !life.has_update() && life.entry.ty != iyakki_store_model::store_installed::Type::Cli {
                    return Err(format!("{}: {} {}", life.entry.title, life.check.label(), life.check.note()).trim().to_string());
                }
                self.plan = None;
                let loaded = self.engine.local_catalogs();
                Box::new(move || Out::Plan(work.plan(&life, &loaded)))
            }
            StoreJob::ApplyUpdate { key } => {
                let Some(plan) = self.plan.take() else { return Err("Look at what the update does first: nothing is updated without the card.".into()) };
                if self.life(&key).map(|l| l.entry.key) != Ok(plan.key.clone()) {
                    return Err("That is not the update that was shown. Look at it first.".into());
                }
                Box::new(move || Out::Text(work.apply(&plan)))
            }
            StoreJob::UpdateAll => Box::new(move || Out::Text(Ok(work.update_all()))),
            StoreJob::Probe { address } => {
                self.need_admin()?;
                let engine = self.engine.clone();
                let fetch = work.fetch.clone();
                Box::new(move || Out::Probe(engine.probe_private(fetch.as_ref(), &address)))
            }
            StoreJob::ReviewFile { path, everyone } => {
                let bytes = self.read_file(&path, iyakki_store_model::pkg::MAX_EXTENSION_PACKAGE_BYTES as u64)?;
                let a = self.actor();
                if everyone && !a.can_shared {
                    return Err("Only administrators can install for everyone.".into());
                }
                let scope = if everyone { Scope::Shared } else { Scope::User(a.user.clone()) };
                let known = self.engine.known_names(&self.items);
                Box::new(move || Out::Review(Ok(work.engine.review_sideload(&work.actor, bytes, scope, &known))))
            }
            StoreJob::ReviewDriverFolder { id, dir } => {
                let dir = std::path::PathBuf::from(dir.trim());
                TileStorePort::check_read(&CxPort(&self.cx), &dir)?;
                let drivers = CxPort(&self.cx).drivers_install();
                let known = self.engine.known_names(&self.items);
                Box::new(move || {
                    Out::Review(drivers.folder_package(&id, &dir, work.engine.now()).map(|(text, _)| work.engine.review_sideload(&work.actor, text.into_bytes(), Scope::Shared, &known)))
                })
            }
            StoreJob::ReviewDriverFile { id, path, accepted } => {
                if id != "mac-facetimehd" {
                    return Err(format!("{id} does not take an Apple driver file"));
                }
                let bytes = self.read_file(&path, iyakki_tile_store::facts::MAX_DRIVER_FILE)?;
                let drivers = CxPort(&self.cx).drivers_install();
                let known = self.engine.known_names(&self.items);
                Box::new(move || Out::Review(drivers.facetime_package(&bytes, accepted, work.engine.now()).map(|(text, _)| work.engine.review_sideload(&work.actor, text.into_bytes(), Scope::Shared, &known))))
            }
        };
        let s2 = slot.clone();
        let run = move || {
            let out = task();
            if let Ok(mut g) = s2.lock() {
                *g = Some(out);
            }
        };
        if self.inline {
            run();
        } else {
            crate::tab::spawn(run);
        }
        self.job = Some(JobHandle { job, slot, line, cancel });
        Ok(())
    }

    fn job_poll(&mut self) -> Option<JobResult> {
        let done = self.job.as_ref()?.slot.lock().ok().and_then(|mut g| g.take())?;
        self.job = None;
        Some(match done {
            Out::Review(r) => JobResult::Review(r.map(|r| {
                let card = review_card(&r);
                self.last = Some(r);
                card
            })),
            Out::Plan(r) => JobResult::Plan(r.map(|p| {
                let card = update_card(&p.key, &p);
                self.plan = Some(p);
                card
            })),
            Out::Text(r) => JobResult::Text(r),
            Out::Probe(r) => JobResult::Probe(r.map(|p| {
                let v = probe_view(&p);
                self.probe = Some(p);
                v
            })),
        })
    }

    fn job_status(&mut self) -> Option<JobStatus> {
        let h = self.job.as_ref()?;
        let line = h.line.lock().map(|l| l.clone()).unwrap_or_default();
        Some(JobStatus { label: h.job.label().into(), line, can_cancel: h.job.cancellable() })
    }

    fn job_cancel(&mut self) -> Result<String, String> {
        let Some(h) = self.job.as_ref() else { return Err("Nothing is running.".into()) };
        if !h.job.cancellable() {
            return Err("This change cannot be stopped half-way: it is put right by itself if it fails.".into());
        }
        h.cancel.store(true, Ordering::SeqCst);
        // the thread ends at its next read and its answer goes nowhere: nothing it read is kept
        self.job = None;
        self.probe = None;
        Ok("Cancelled. Nothing was changed.".into())
    }

    // ---- the key check, sticks, publishing, licences, Buy and publishers

    fn pin_probe(&mut self, name: &str, fingerprint: &str) -> Result<String, String> {
        self.need_admin()?;
        let Some(p) = self.probe.clone() else { return Err("Read the store first: nothing is added without its key check.".into()) };
        self.engine.pin_probed(&self.actor(), name, &p, fingerprint)?;
        self.probe = None;
        match &p.tls {
            Some(t) => {
                self.audit("store.source_add", &format!("{} key pinned {}; certificate pinned {}", p.url, p.fingerprint, t.sha256));
                Ok(format!("Added {} with its key and its server's certificate pinned.", if name.trim().is_empty() { &p.name } else { name.trim() }))
            }
            None => {
                self.audit("store.source_add", &format!("{} key pinned {}", p.url, p.fingerprint));
                Ok(format!("Added {} with its key pinned.", if name.trim().is_empty() { &p.name } else { name.trim() }))
            }
        }
    }

    fn find_sticks(&mut self) -> Result<String, String> {
        self.need_admin()?;
        let found = CxPort(&self.cx).facts().stick_stores();
        if found.is_empty() {
            return Err("No store found on mounted sticks. Plug one in and try again.".into());
        }
        let mut added = 0;
        for d in &found {
            if self.engine.add_source(&self.actor(), "USB stick", SourceKind::Folder, &d.display().to_string()).is_ok() {
                added += 1;
            }
        }
        self.audit("store.source_add", &format!("{added} stick store(s)"));
        Ok(format!("Found {} store(s) on sticks, {added} added.", found.len()))
    }

    fn set_publish_target(&mut self, id: &str) -> Result<String, String> {
        self.need_admin()?;
        let cfg = self.engine.config();
        if id.is_empty() {
            self.engine.set_publish_target(&self.actor(), "")?;
            return Ok("Publishing has no default catalog now.".into());
        }
        let Some(s) = cfg.sources.iter().find(|c| c.id == id) else { return Err("There is no such catalog.".into()) };
        if s.pin.is_empty() {
            return Err("Publishing goes only to a private catalog whose key was checked.".into());
        }
        self.engine.set_publish_target(&self.actor(), id)?;
        self.audit("store.publish_target", id);
        Ok(format!("Publishing goes to {} by default.", s.name))
    }

    fn add_licence_clipboard(&mut self) -> Result<String, String> {
        let text = crate::ui::clipboard::latest().ok_or_else(|| "The clipboard has no text. Copy the licence first, or choose a file.".to_string())?;
        self.add_licence_text(&text)
    }

    fn add_licence_waiting(&mut self) -> Result<String, String> {
        use iyakki_store_model::store_licencelink::{PENDING_APP, PENDING_KEY};
        let facts = CxPort(&self.cx).facts();
        let user = self.user();
        let Some(text) = facts.pending_licence(&user, PENDING_APP, PENDING_KEY) else { return Err("No licence is waiting. When a seller's page hands one over it waits here.".into()) };
        // kept only when good; taken from the waiting place either way
        facts.clear_pending_licence(&user, PENDING_APP, PENDING_KEY);
        self.add_licence_text(&text).map_err(|e| format!("The licence from the seller's page was not accepted: {e}"))
    }

    fn buy_url(&mut self, kind: &str, name: &str) -> Result<String, String> {
        let Some(it) = self.find(kind, name).cloned() else { return Err("That item is not in the catalogs any more.".into()) };
        if it.state != State::Locked {
            return Err("Buying is only for a paid app that is locked. Demo apps are made up and nothing is sold.".into());
        }
        let url = self.engine.checkout_url(&it.entry.name, &it.entry.meta.pricing).map_err(|e| format!("Buying is not possible: {e}."))?;
        self.audit("store.buy", &it.entry.name);
        Ok(url)
    }

    fn publishers(&mut self) -> Vec<PublisherRow> {
        let items = self.engine.items(&self.actor(), &self.engine.local_catalogs());
        iyakki_store_model::store_core::publishers(&items).into_iter().map(|p| PublisherRow { id: p.id, name: p.name, trust: trust_of(p.level), apps: p.apps, url: p.url }).collect()
    }

    // ---- the Drivers page

    fn drivers(&mut self) -> DriversInfo {
        use iyakki_tile_store::drivers::Delivery;
        let items = self.engine.items(&self.actor(), &self.engine.local_catalogs());
        let view = CxPort(&self.cx).drivers_read();
        let mut pane = iyakki_tile_store::store_drivers::Pane::default();
        pane.refresh(&*view);
        DriversInfo {
            machine: pane.machine.clone(),
            rows: pane
                .rows
                .iter()
                .map(|r| DriverRow {
                    id: r.id.clone(),
                    title: r.title.clone(),
                    summary: r.summary.clone(),
                    availability: r.availability_word.clone(),
                    status: r.status_word.clone(),
                    detail: r.detail.clone(),
                    installed: r.installed,
                    off: r.off,
                    from: match r.delivery {
                        Delivery::Builtin => DriverFrom::Catalog,
                        Delivery::Folder => DriverFrom::Folder,
                        Delivery::Extract => DriverFrom::File,
                        Delivery::Info => DriverFrom::Info,
                    },
                    item: items.iter().find(|i| i.entry.id == r.id).map(|i| (i.entry.kind.clone(), i.entry.name.clone())),
                    why: r.why.clone(),
                })
                .collect(),
        }
    }

    fn setup(&mut self) -> Option<Box<dyn iyakki_ui_sdk::setup::SetupPort>> {
        Some(Box::new(super::setup_sdk::CoreSetupPort::new(&self.cx)))
    }

    fn remove_driver(&mut self, id: &str) -> Result<String, String> {
        let me = Scope::Shared;
        if self.engine.installed_version("extension", id, &me).is_none() && !self.engine.is_disabled("extension", id, &me) {
            return Err(format!("{id} is not installed."));
        }
        self.engine.remove(&self.actor(), "extension", id, &me)?;
        self.audit("store.remove", &format!("extension {id}"));
        Ok(format!("Removed {id}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::StoreSdkTile;

    fn member(optional: bool, state: iyakki_store_model::store_bundle::MemberState) -> iyakki_store_model::store_bundle::MemberCard {
        iyakki_store_model::store_bundle::MemberCard { id: "holo".into(), title: String::new(), kind: "hologram".into(), optional, state, lines: vec![], note: String::new() }
    }

    #[test]
    fn a_bundle_member_that_will_be_left_out_says_so_on_the_default_card() {
        use iyakki_store_model::store_bundle::MemberState::{Install, Skip};
        let skip = member_asks(&member(true, Skip("not supported by this IYAKKI".into())));
        assert!(skip.iter().any(|(t, _)| t == "not supported by this IYAKKI: left out"), "{skip:?}");
        let newer = member_asks(&member(true, Skip("needs a newer IYAKKI".into())));
        assert!(newer.iter().any(|(t, _)| t.contains("needs a newer IYAKKI") && t.contains("left out")), "{newer:?}");
        let required = member_asks(&member(false, Skip("not supported by this IYAKKI".into())));
        assert!(required.iter().any(|(t, _)| t.contains("left out") && t.contains("the install is refused")), "{required:?}");
        let fine = member_asks(&member(true, Install));
        assert!(fine.iter().all(|(t, _)| !t.contains("left out")), "{fine:?}");
    }
    use crate::apps::App;

    #[test]
    fn the_port_reads_the_catalogs_of_the_account_and_refuses_what_is_not_there_in_words() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-port");
        let mut p = CoreStorePort::new(&cx);
        let items = p.items("");
        // whatever the catalogs hold, the port never installs what was not reviewed
        assert!(p.install("skill", "nope").unwrap_err().contains("Review it first"));
        assert!(p.review("skill", "no-such-item", "").unwrap_err().contains("not in the catalogs"));
        assert!(p.remove("skill", "no-such-item").is_err());
        for it in &items {
            assert!(!it.title.is_empty() && !it.kind.is_empty(), "{it:?}");
        }
    }

    #[test]
    fn installed_is_read_from_the_lifecycle_and_every_change_that_names_nothing_installed_is_refused_in_words() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-installed");
        let mut p = CoreStorePort::new(&cx);
        for i in p.installed() {
            assert!(!i.title.is_empty() && !i.key.is_empty() && !i.type_label.is_empty(), "{i:?}");
        }
        assert!(p.plan_update("skill:no-such").unwrap_err().contains("Nothing installed is called"));
        assert!(p.apply_update("skill:no-such").unwrap_err().contains("Look at what the update does first"), "an update needs its card");
        assert!(p.set_pinned("skill:no-such", true).is_err() && p.set_enabled("skill:no-such", false).is_err() && p.rollback("skill:no-such").is_err());
        assert!(p.plan_remove("skill:no-such").is_err());
        assert!(p.remove_installed("skill:no-such", true, "no-such").is_err());
        assert!(p.update_all_preview().iter().all(|r| !r.0.is_empty()));
    }

    #[test]
    fn the_data_copies_of_an_item_are_read_from_the_engine_and_a_restore_of_what_is_not_installed_is_refused_in_words() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-snapshots");
        let mut p = CoreStorePort::new(&cx);
        assert!(p.data_snapshots("skill:no-such").unwrap_err().contains("Nothing installed is called"));
        assert!(p.restore_data("skill:no-such", "pre-update-1.0.0-1").unwrap_err().contains("Nothing installed is called"));
        for i in p.installed() {
            assert!(p.data_snapshots(&i.key).is_ok(), "{i:?}");
            assert!(p.restore_data(&i.key, "no-such-copy").is_err(), "a copy that is not there is refused: {i:?}");
        }
    }

    #[test]
    fn an_administrator_adds_switches_and_removes_a_catalog_and_the_settings_are_read_back() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-settings");
        let mut p = CoreStorePort::new(&cx);
        let before = p.settings();
        assert!(before.admin && before.sources.is_empty());
        p.add_catalog("My stick", "/mnt/usb/iyakki-store", true).unwrap();
        let s = p.settings();
        assert_eq!(s.sources.len(), 1);
        assert!(s.sources[0].folder && s.sources[0].enabled && s.catalog_shown, "{s:?}");
        assert!(p.add_catalog("again", "/mnt/usb/iyakki-store", true).unwrap_err().contains("already"));
        assert!(p.add_catalog("bad", "ftp://nowhere", false).is_err());
        let id = s.sources[0].id.clone();
        assert_eq!(p.toggle_catalog(&id), Ok(false));
        assert!(!p.settings().sources[0].enabled);
        assert!(p.remove_catalog(&id).unwrap().contains("My stick"));
        assert!(p.settings().sources.is_empty());
        p.set_catalog_shown(true).unwrap();
        assert!(p.settings().catalog_switch);
        assert!(p.trust_key("short", "Acme").is_err());
        p.trust_key(&format!("01{}", "00".repeat(31)), "Acme").unwrap();
        assert!(p.settings().trusted_keys.iter().any(|(_, l)| l == "Acme"));
    }

    #[test]
    fn a_person_without_the_settings_right_reads_the_settings_and_every_change_is_refused() {
        let mut cx = crate::apps::tests::cx_with_admin_store("store-sdk-settings-user");
        cx.session.policy = iyakki_sec::policy::Role::User.template();
        let mut p = CoreStorePort::new(&cx);
        assert!(!p.settings().admin);
        assert!(p.add_catalog("x", "/mnt/usb/x", true).is_err());
        assert!(p.set_catalog_shown(true).is_err());
        assert!(p.set_daily_check(true).unwrap_err().contains("administrators"));
        assert!(p.trust_key(&format!("01{}", "00".repeat(31)), "Acme").is_err());
        assert!(p.settings().sources.is_empty(), "nothing was added");
    }

    #[test]
    fn a_licence_is_read_only_from_a_file_the_person_may_read_and_a_bad_one_is_refused_in_words() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-licence");
        let mut p = CoreStorePort::new(&cx);
        assert!(p.add_licence("/definitely/not/here.lic").is_err());
        let dir = crate::apps::tests::temp_dir("store-sdk-licence-file");
        let f = dir.join("junk.lic");
        std::fs::write(&f, "this is not a licence").unwrap();
        assert!(p.add_licence(&f.display().to_string()).is_err(), "a text that is no licence is not kept");
    }

    fn first_key(p: &mut CoreStorePort) -> String {
        let items = p.items("");
        let it = items.first().expect("the built-in catalog lists something");
        it.id()
    }

    #[test]
    fn an_order_inside_a_group_is_the_usual_screens_file_and_both_read_it() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-order");
        let mut p = CoreStorePort::new(&cx);
        let items = p.items("");
        let (a, b) = (items[0].id(), items[1].id());
        p.create_group("Work").unwrap();
        let g = p.org().groups[0].id.clone();
        assert!(p.place_item(&a, &g, "").unwrap().contains("Work"));
        assert!(p.place_item(&b, &g, &a).unwrap().contains("Work"));
        assert_eq!(p.org().order, vec![(g.clone(), vec![b.clone(), a.clone()])]);
        assert_eq!(Org::load(p.engine.dir(), "root").arrange(Some(&g), vec![a.clone(), b.clone()]), vec![b.clone(), a.clone()], "the usual screen reads the same order");
        assert_eq!(p.nudge_item(&b, &[b.clone(), a.clone()], 1).unwrap(), "Moved down.");
        assert_eq!(p.org().order, vec![(g.clone(), vec![a.clone(), b.clone()])]);
        assert!(p.place_item(&a, "nope", "").is_err());
        assert!(p.place_item("skill:no-such-item", &g, "").unwrap_err().contains("not in the catalogs"));
        assert!(p.place_item(&a, "", "").unwrap().contains("Ungrouped"));
        assert!(p.org().group_of(&a).is_none());
    }

    #[test]
    fn the_arrangement_is_the_usual_screens_file_titles_tags_groups_the_store_and_the_view_round_trip() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-org");
        let mut p = CoreStorePort::new(&cx);
        let key = first_key(&mut p);
        assert!(p.set_title(&key, "Mine").unwrap().contains("Mine"));
        assert_eq!(p.org().alias, vec![(key.clone(), "Mine".to_string())]);
        assert_eq!(Org::load(p.engine.dir(), "root").alias_of(&key), Some("Mine"), "the same file the usual screen reads");
        assert!(p.set_title(&key, &"x".repeat(60)).unwrap_err().contains("at most 40"));
        assert!(p.set_title("skill:no-such-item", "x").unwrap_err().contains("not in the catalogs"));
        assert!(p.set_title(&key, "").unwrap().contains("real one"));
        assert!(p.org().alias.is_empty());
        assert!(p.set_tags(&key, "work, Big Files").unwrap().contains("2 tags"));
        assert_eq!(p.org().tags, vec![(key.clone(), vec!["big-files".to_string(), "work".to_string()])]);
        assert!(p.set_tags(&key, "a,b,c,d,e,f,g,h,i").unwrap_err().contains("at most 8"));
        p.create_group("Work").unwrap();
        assert!(p.create_group("work").unwrap_err().contains("already a group"));
        let id = p.org().groups[0].id.clone();
        assert!(p.move_item(&key, &id).unwrap().contains("Work"));
        assert_eq!(p.org().assign, vec![(key.clone(), id.clone())]);
        assert_eq!(p.toggle_group(&id), Ok(true));
        assert_eq!(p.toggle_group(&id), Ok(false));
        let colour = p.org().groups[0].colour;
        p.recolour_group(&id).unwrap();
        assert_ne!(p.org().groups[0].colour, colour);
        assert!(p.rename_group(&id, "Home").unwrap().contains("Home"));
        assert!(p.set_org_view("sideways").is_err());
        p.set_org_view("groups").unwrap();
        assert_eq!(p.org().view, "groups");
        p.set_org_view("").unwrap();
        assert!(p.delete_group(&id).unwrap().contains("1 item is ungrouped"));
        assert!(p.org().groups.is_empty() && p.org().assign.is_empty());
        assert!(p.move_item(&key, "g99").unwrap_err().contains("no such group"));
        p.set_store_choice("src-1");
        assert_eq!(p.store_choice(), "src-1");
        p.set_store_choice("../x y");
        assert_eq!(p.store_choice(), "xy", "what is kept is only letters, digits and dashes");
        p.set_store_choice("");
        assert_eq!(CoreStorePort::new(&cx).store_choice(), "");
    }

    #[test]
    fn a_rating_is_kept_in_the_usual_screens_file_and_a_comment_with_a_credential_is_refused() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-rating");
        let mut p = CoreStorePort::new(&cx);
        let key = first_key(&mut p);
        assert!(p.rating(&key).is_none());
        p.set_rating(&key, 4, "works for me").unwrap();
        assert_eq!(p.rating(&key), Some(Rating { stars: 4, comment: "works for me".into() }));
        assert!(p.set_rating(&key, 6, "").unwrap_err().contains("1 to 5"));
        assert!(p.set_rating(&key, 4, "-----BEGIN PRIVATE KEY----- abc").is_err(), "a credential is not kept");
        assert!(p.set_rating("skill:no-such-item", 3, "").is_err());
        p.forget_rating(&key).unwrap();
        assert!(p.rating(&key).is_none());
    }

    #[test]
    fn the_reader_of_a_job_keeps_a_progress_line_and_stops_at_cancel() {
        struct Two;
        impl Fetch for Two {
            fn get(&self, _url: &str, _max: usize) -> Result<Vec<u8>, String> {
                Ok(vec![0; 2048])
            }
        }
        let line = Arc::new(Mutex::new(String::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        let w = Watched { inner: Arc::new(Two), line: line.clone(), cancel: cancel.clone(), bytes: Default::default() };
        w.get("https://store.example.test/catalog.json", 4096).unwrap();
        assert_eq!(*line.lock().unwrap(), "Read store.example.test: 2 KB so far");
        w.get("https://store.example.test/pkg.iyp", 4096).unwrap();
        assert_eq!(*line.lock().unwrap(), "Read store.example.test: 4 KB so far");
        cancel.store(true, Ordering::SeqCst);
        assert_eq!(w.get("https://store.example.test/other", 4096).unwrap_err(), "Cancelled.");
    }

    #[test]
    fn jobs_run_the_reads_off_the_calling_thread_say_what_cannot_be_cancelled_and_refuse_in_words() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-jobs");
        let mut p = CoreStorePort::new(&cx);
        assert_eq!(p.job_cancel().unwrap_err(), "Nothing is running.");
        p.job_start(StoreJob::Refresh).unwrap();
        assert!(p.job_start(StoreJob::Refresh).unwrap_err().contains("Wait for the current job"));
        let st = p.job_status().unwrap();
        assert!(st.can_cancel && st.label.contains("catalogs"), "{st:?}");
        assert!(matches!(p.job_poll(), Some(JobResult::Text(_))));
        assert!(p.job_status().is_none() && p.job_poll().is_none());
        // cancelling a read drops it
        p.job_start(StoreJob::Refresh).unwrap();
        assert!(p.job_cancel().unwrap().contains("Nothing was changed"));
        assert!(p.job_poll().is_none());
        // a change cannot be cut off
        p.job_start(StoreJob::UpdateAll).unwrap();
        assert!(!p.job_status().unwrap().can_cancel);
        assert!(p.job_cancel().unwrap_err().contains("cannot be stopped half-way"));
        assert!(matches!(p.job_poll(), Some(JobResult::Text(Ok(_)))));
        // refusals come at the start, in words
        assert!(p.job_start(StoreJob::ApplyUpdate { key: "skill:x".into() }).unwrap_err().contains("Look at what the update does first"));
        assert!(p.job_start(StoreJob::PlanUpdate { key: "skill:no-such".into() }).unwrap_err().contains("Nothing installed is called"));
        assert!(p.job_start(StoreJob::Review { kind: "skill".into(), name: "no-such".into(), store: String::new() }).unwrap_err().contains("not in the catalogs"));
        assert!(p.job_start(StoreJob::ReviewFile { path: "/definitely/not/here.iyp".into(), everyone: false }).is_err());
        assert!(p.job_start(StoreJob::ReviewDriverFile { id: "wifi".into(), path: "/x".into(), accepted: true }).unwrap_err().contains("does not take an Apple driver file"));
        // a folder that is not there is found by the job itself and said in words
        p.job_start(StoreJob::ReviewDriverFolder { id: "wifi".into(), dir: "/definitely/not/here".into() }).unwrap();
        assert!(matches!(p.job_poll(), Some(JobResult::Review(Err(_)))));
    }

    #[test]
    fn a_store_address_is_read_first_the_plain_add_is_refused_and_a_person_who_is_not_an_administrator_cannot_add_pin_or_publish() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-probe");
        let mut p = CoreStorePort::new(&cx);
        assert!(p.add_catalog("Team", "https://team.example.test/catalog.json", false).unwrap_err().contains("key fingerprint is compared"), "KI-1722: no unchecked address");
        assert!(p.settings().sources.is_empty());
        assert!(p.pin_probe("Team", "ab12").unwrap_err().contains("Read the store first"));
        p.job_start(StoreJob::Probe { address: "ftp://nope".into() }).unwrap();
        match p.job_poll() {
            Some(JobResult::Probe(Err(e))) => assert!(e.contains("https://"), "{e}"),
            other => panic!("{other:?}"),
        }
        p.job_start(StoreJob::Probe { address: "https://team.example.test/catalog.json".into() }).unwrap();
        assert!(matches!(p.job_poll(), Some(JobResult::Probe(Err(_)))), "an offline store cannot be read, so it cannot be added");
        assert!(p.pin_probe("Team", "ab12").is_err());
        assert!(p.set_publish_target("nope").unwrap_err().contains("no such catalog"));
        assert_eq!(p.find_sticks().unwrap_err(), "No store found on mounted sticks. Plug one in and try again.");
        p.add_catalog("Stick", "/mnt/usb/store", true).unwrap();
        let id = p.settings().sources[0].id.clone();
        assert!(p.set_publish_target(&id).unwrap_err().contains("whose key was checked"));
        let mut user = crate::apps::tests::cx_with_admin_store("store-sdk-probe-user");
        user.session.policy = iyakki_sec::policy::Role::User.template();
        let mut q = CoreStorePort::new(&user);
        assert!(q.job_start(StoreJob::Probe { address: "https://team.example.test/catalog.json".into() }).unwrap_err().contains("administrators"));
        assert!(q.pin_probe("x", "y").unwrap_err().contains("administrators") && q.find_sticks().is_err() && q.set_publish_target("").is_err());
    }

    #[test]
    fn buy_licence_waiting_publishers_drivers_and_the_install_of_a_file_say_what_is_wrong_in_words() {
        let cx = crate::apps::tests::cx_with_admin_store("store-sdk-misc");
        let mut p = CoreStorePort::new(&cx);
        let items = p.items("");
        let free = items.iter().find(|i| i.standing != Standing::Locked).expect("an item that is not locked");
        assert!(p.buy_url(&free.kind, &free.name).unwrap_err().contains("only for a paid app"));
        assert!(p.buy_url("skill", "no-such").is_err());
        assert!(p.add_licence_waiting().unwrap_err().contains("No licence is waiting"));
        assert!(!p.settings().licence_waiting);
        assert!(p.settings().official_address.is_empty(), "the project has not published its store yet");
        let ps = p.publishers();
        assert!(ps.iter().all(|x| !x.name.is_empty() && x.apps > 0), "{ps:?}");
        let d = p.drivers();
        assert!(d.rows.iter().all(|r| !r.id.is_empty() && !r.title.is_empty()), "{d:?}");
        assert!(p.remove_driver("no-such-pack").unwrap_err().contains("not installed"));
        let dir = crate::apps::tests::temp_dir("store-sdk-file");
        let f = dir.join("junk.iyp");
        std::fs::write(&f, "this is not a package").unwrap();
        p.job_start(StoreJob::ReviewFile { path: f.display().to_string(), everyone: false }).unwrap();
        match p.job_poll() {
            Some(JobResult::Review(Ok(card))) => assert!(!card.can_install(), "a text that is no package cannot be installed: {card:?}"),
            Some(JobResult::Review(Err(_))) => {}
            other => panic!("{other:?}"),
        }
        assert!(p.install("skill", "junk").is_err(), "a review that does not pass installs nothing");
    }

    #[test]
    fn the_tile_opens_the_store_app_and_names_it_like_the_usual_screen() {
        let t = StoreSdkTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Store", false));
    }

    #[test]
    fn a_fingerprint_the_store_already_groups_is_shown_as_the_store_groups_it() {
        // KI-41200: the store gives eight groups of four with spaces; chunking the text again cut the groups wrongly
        let own = "D05B 77B4 0F31 2CE2 5290 BE6E 0FE5 D26F";
        let p = Probe { name: "LAN".into(), id: "lan".into(), key: "k".into(), fingerprint: own.into(), serial: 1, entries: 2, url: "https://store.lan/catalog.json".into(), trust: "t".into(), tls: None };
        assert_eq!(probe_view(&p).fingerprint, own);
        let plain = Probe { fingerprint: own.replace(' ', ""), ..p };
        assert_eq!(probe_view(&plain).fingerprint, own, "an ungrouped one is grouped in fours");
    }

    #[test]
    fn the_probe_card_carries_the_certificate_line_only_for_a_store_behind_a_private_certificate() {
        let mut p = Probe { name: "LAN".into(), id: "lan".into(), key: "k".into(), fingerprint: "ABCD1234".into(), serial: 1, entries: 2, url: "https://store.lan/catalog.json".into(), trust: "t".into(), tls: None };
        assert_eq!(probe_view(&p).tls, "");
        p.tls = Some(iyakki_store_model::store_catalog::CertFacts { sha256: "ab".repeat(32), subject: "CN=store.lan".into(), not_after: "2027-03-01".into() });
        let v = probe_view(&p);
        assert!(v.tls.contains("CN=store.lan") && v.tls.contains("2027-03-01") && v.tls.contains("ABAB ABAB"), "{}", v.tls);
        assert_eq!(v.fingerprint, "ABCD 1234", "the key line is unchanged");
    }
}
