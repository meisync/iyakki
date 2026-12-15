//! The lead assistant's tools for system components (docs/development/COMPONENT-UPDATES-PLAN.md): `components_status` (read-only) shows
//! what the pinned private stores offer for the device's channel, what is installed, and the plan in plain words (sizes, delta or whole
//! file, restart or not, anything the installed parts cannot support). It contacts only stores the person added and pinned and reads
//! their signed list (checked against the pinned key); it never downloads an artifact or applies anything.
//!
//! `components_apply` installs the plan: a hard ask that never gets a session grant. The approval card IS the review (what changes, sizes,
//! restart needed or not, what is kept for going back); approving it makes the [`Approval`] that `compapply::apply_staged` requires, bound
//! to that exact plan, so a list that changed after the card was shown is not applied.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use crate::store::compmanifest::{self as cm, Doc};
use crate::store::compapply::{self, Applied, Approval, Review};
use crate::store::components::{self as comps, human, Installed, PinnedStore};
use crate::store::ghrelease;
pub use iyakki_shared::componentstools::{PROMPT_RULE};


pub const TOOL: &str = "components_status";
pub const APPLY_TOOL: &str = "components_apply";
pub const CHANNEL_TOOL: &str = "components_channel_set";
pub const GH_STATUS_TOOL: &str = "github_update_status";
pub const GH_SET_TOOL: &str = "github_update_set";
pub const GH_CHECK_TOOL: &str = "github_update_check";

pub fn is_components_tool(n: &str) -> bool {
    n == TOOL || n == APPLY_TOOL || n == CHANNEL_TOOL || n == GH_STATUS_TOOL || n == GH_SET_TOOL || n == GH_CHECK_TOOL
}

/// The digest of everything one approval covers: the plan's digest, the release tag and the list of apps.
pub fn bind(digest: &str, tag: &str, apps: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(format!("{digest}|{tag}|{apps}"));
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The approval of ONE person for what the core would show now: the review is made again here from the signed list, and the review the caller brings must carry the same plan digest and the same
/// bound digest (plan, release tag, apps). The caller's text and numbers are never used. A review that differs, or an empty one, is refused and nothing is installed (H2).
pub fn approval_for(be: &dyn Backend, store: &PinnedStore, channel: &str, shown: &Review, user: &str) -> Result<Approval, String> {
    let (_plan, fresh) = be.review_for(store, channel)?;
    let same = !shown.digest.is_empty() && shown.digest == fresh.digest && shown.bound == fresh.bound;
    if !same {
        return Err("The store's list changed since the plan was shown (or the plan shown is not the one the core made), so nothing was installed. Ask again to see the new plan.".into());
    }
    Ok(Approval::given(&fresh, user))
}

/// What the tool needs from the machine (a fake in tests).
pub trait Backend: Send + Sync {
    /// The private stores the person added with their key pinned.
    fn stores(&self) -> Vec<PinnedStore>;
    fn installed(&self) -> Installed;
    /// The store's list, checked against its pinned key. Slow (network).
    fn fetch(&self, store: &PinnedStore) -> Result<Doc, String>;
    /// The newest list serial this device saw from the store (older ones are refused).
    fn last_serial(&self, _store: &PinnedStore) -> Option<u64> {
        None
    }
    /// The plan and the card text for one store and channel (a read of its signed list; nothing is downloaded).
    fn review_for(&self, store: &PinnedStore, channel: &str) -> Result<(comps::Plan, Review), String> {
        let doc = self.fetch(store)?;
        let channel = ghrelease::effective_channel(store, channel);
        let plan = comps::plan(&doc, &store.name, channel, &self.installed(), self.last_serial(store))?;
        if plan.steps.is_empty() {
            return Err(format!("{} has nothing newer for channel {channel}.", store.name));
        }
        let release = compapply::release_of(&plan, None)?;
        let mut rev = compapply::review(&plan, Some(&release));
        if ghrelease::is_github(&store.base) {
            // what changes in groups, that data is kept and whether a restart is asked (the digest still binds the plan)
            rev.text = format!("{}\n{}", rev.text, ghrelease::change_text(&plan));
            // the apps the release lists are updated in the same approval, through the store's own path (F-UPD-39)
            let mut listed = String::new();
            match self.release_apps(store) {
                Ok(apps) if !apps.is_empty() => {
                    rev.text = format!("{}\nApps this release lists: {}. After the components they are updated through the store's own update path: each is checked by the store as for any update, and one that asks for new permissions, is pinned or is not installed is skipped and said.", rev.text, apps.iter().map(|a| format!("{} {}", a.name, a.version)).collect::<Vec<_>>().join(", "));
                    let mut names: Vec<String> = apps.iter().map(|a| format!("{}={}", a.name, a.version)).collect();
                    names.sort();
                    listed = names.join(",");
                }
                Ok(_) => {}
                Err(e) => {
                    rev.text = format!("{}\nThe apps of this release could not be read, so none will be updated now: {e}", rev.text);
                    listed = "unreadable".into();
                }
            }
            // what the person approves is the plan, the release tag and the apps list together (H2): the core makes this again when it applies
            rev.bound = bind(&rev.digest, &doc.id, &listed);
        }
        Ok((plan, rev))
    }
        /// The apps a GitHub release lists (checked against its signed sums); empty for a release or store that lists none.
    fn release_apps(&self, _store: &PinnedStore) -> Result<Vec<ghrelease::AppRef>, String> {
        Ok(vec![])
    }
    /// Update those apps through the store's own update path; one plain line each result. The default cannot.
    fn apply_release_apps(&self, _store: &PinnedStore, _apps: &[ghrelease::AppRef]) -> Vec<String> {
        vec![]
    }
    /// [`Backend::apply_approved`] for the plan the person approved and then, only when that went well and the source is a GitHub release,
    /// the apps the release lists, in the same approval. A failed component install touches no app.
    fn apply_with_apps(&self, store: &PinnedStore, channel: &str, approval: &Approval) -> Result<Applied, String> {
        let mut done = self.apply_approved(store, channel, approval)?;
        if ghrelease::is_github(&store.base) {
            match self.release_apps(store) {
                Ok(apps) if !apps.is_empty() => done.lines.extend(self.apply_release_apps(store, &apps)),
                Ok(_) => {}
                Err(e) => done.lines.push(format!("The apps of this release were not updated: {e}")),
            }
        }
        Ok(done)
    }
    /// Download, check and install the plan the person approved. Slow. The default cannot (a backend without a device).
    fn apply_approved(&self, _store: &PinnedStore, _channel: &str, _approval: &Approval) -> Result<Applied, String> {
        Err("applying system components is not available here".into())
    }
    /// The channel this computer takes components from (stable until the person chooses another).
    fn channel(&self) -> String {
        "stable".into()
    }
    /// Choose the channel of this computer (stable, beta or nightly), kept for the next start.
    fn set_channel(&self, _channel: &str) -> Result<(), String> {
        Err("choosing a component channel is not available here".into())
    }
    /// The GitHub releases source: its switches (none: this backend has no such source).
    fn github_settings(&self) -> Option<ghrelease::Settings> {
        None
    }
    /// Change the switches; the answer is one sentence.
    fn github_set(&self, _enabled: Option<bool>, _repo: Option<&str>) -> Result<String, String> {
        Err("GitHub updates are not available here".into())
    }
    /// Ask GitHub now; the answer is one sentence.
    fn github_check(&self) -> Result<String, String> {
        Err("GitHub updates are not available here".into())
    }
    /// Who approved (for the audit trail).
    fn approver(&self) -> String {
        "chat".into()
    }
}

pub struct ComponentsTools {
    inner: Arc<dyn Tools>,
    backend: Arc<dyn Backend>,
    /// The digest of the plan the last card showed (the approval is only valid for that plan).
    shown: Mutex<Option<String>>,
}

impl ComponentsTools {
    pub fn new(inner: Arc<dyn Tools>, backend: Arc<dyn Backend>) -> ComponentsTools {
        ComponentsTools { inner, backend, shown: Mutex::new(None) }
    }

    /// Which store and channel a call means: the named store, else the only one.
    fn pick(&self, args: &Value) -> Result<(PinnedStore, String), String> {
        let channel = args.get("channel").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty()).map_or_else(|| self.backend.channel(), str::to_string);
        if !cm::valid_channel(&channel) {
            return Err(format!("`{channel}` is not a channel name (for example stable, beta, nightly)"));
        }
        let stores = self.backend.stores();
        let want = args.get("store").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty());
        match (want, stores.len()) {
            (_, 0) => Err("No private store with a pinned key is added, so there is nothing to install from. The person adds one in STORE, Settings, Catalogs (confirming its key fingerprint).".into()),
            (Some(n), _) => stores.into_iter().find(|s| s.name.eq_ignore_ascii_case(n)).map(|s| (s, channel)).ok_or_else(|| format!("no pinned store is named {n:?}")),
            (None, 1) => stores.into_iter().next().map(|s| (s, channel)).ok_or_else(|| "no store".to_string()),
            (None, _) => Err(format!("several stores are added ({}): say which with `store`", stores.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))),
        }
    }

    /// The card: the review of the plan as it is now, remembering its digest.
    fn card(&self, args: &Value) -> Result<String, String> {
        let (store, channel) = self.pick(args)?;
        let (_plan, rev) = self.backend.review_for(&store, &channel)?;
        *self.shown.lock().unwrap_or_else(|e| e.into_inner()) = Some(rev.bound.clone());
        Ok(rev.text)
    }

    fn apply(&self, args: &Value) -> Result<String, String> {
        let (store, channel) = self.pick(args)?;
        let (_plan, rev) = self.backend.review_for(&store, &channel)?;
        let shown = self.shown.lock().unwrap_or_else(|e| e.into_inner()).take();
        match shown {
            Some(d) if d == rev.bound => {}
            Some(_) => return Err("The store's list changed after the card was shown, so nothing was installed. Ask again to see the new plan.".into()),
            None => return Err("No plan was shown to the person, so nothing was installed.".into()),
        }
        let approval = Approval::given(&rev, &self.backend.approver());
        let done = self.backend.apply_with_apps(&store, &channel, &approval)?;
        Ok(done.text())
    }

    fn set_channel(&self, args: &Value) -> Result<String, String> {
        let ch = args.get("channel").and_then(Value::as_str).map(str::trim).unwrap_or("");
        self.backend.set_channel(ch)?;
        Ok(format!("{} The next check, review and install use it.", compapply::channel_sentence(ch)))
    }

    fn gh_status(&self) -> Result<String, String> {
        let s = self.backend.github_settings().ok_or("GitHub updates are not available here")?;
        Ok(format!("GitHub release updates are {} (from {}). Nothing is downloaded by the check; the person approves the install.", if s.enabled { "on" } else { "off" }, s.repo))
    }

    fn gh_set(&self, args: &Value) -> Result<String, String> {
        let (en, repo) = Self::gh_args(args);
        self.backend.github_set(en, repo)
    }

    fn gh_args(args: &Value) -> (Option<bool>, Option<&str>) {
        (args.get("enabled").and_then(Value::as_bool), args.get("repo").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty()))
    }

    fn status(&self, args: &Value) -> Result<String, String> {
        let own = self.backend.channel();
        let channel = args.get("channel").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty()).unwrap_or(own.as_str());
        if !cm::valid_channel(channel) {
            return Err(format!("`{channel}` is not a channel name (for example stable, beta, nightly)"));
        }
        let stores = self.backend.stores();
        if stores.is_empty() {
            return Ok("No private store with a pinned key is added, so there is nothing to ask for system components. The person adds one in STORE, Settings, Catalogs (confirming its key fingerprint).".into());
        }
        let inst = self.backend.installed();
        let mut out = vec![format!("Channel on this computer: {own}."), if inst.versions.is_empty() { "Installed components: none on record yet (this device has not recorded component versions).".to_string() } else { format!("Installed components: {}.", inst.versions.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")) }];
        for s in &stores {
            match self.backend.fetch(s) {
                Err(e) => out.push(format!("{}: {e}", s.name)),
                Ok(doc) => {
                    let channel = ghrelease::effective_channel(s, channel);
                    let offered: Vec<String> = cm::COMPONENTS.iter().filter_map(|c| doc.latest(c, channel).map(|e| format!("{c} {} ({})", e.version, human(e.size)))).collect();
                    out.push(format!("{} offers in channel {channel}: {}.", s.name, if offered.is_empty() { "no system components".to_string() } else { offered.join(", ") }));
                    match comps::plan(&doc, &s.name, channel, &inst, self.backend.last_serial(s)) {
                        Ok(p) => out.push(comps::plan_text(&p)),
                        Err(e) => out.push(e),
                    }
                }
            }
        }
        Ok(out.join("\n"))
    }
}

impl Tools for ComponentsTools {

    fn inner_tools(&self) -> Option<&dyn Tools> {

        Some(&*self.inner)

    }
    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_components_tool(&d.spec.name));
        v.push(ToolDef { spec: ToolSpec { name: APPLY_TOOL.into(), description: "Install the system components (kernel, boot, base, core, kernel layer) a pinned private store offers, as components_status planned them. Always asks: the card shows what changes, sizes, whether a restart is needed and what is kept to go back to. Downloads, checks every file against the store's signed list, installs through the update machinery (the previous version stays in the boot menu), and never restarts the computer by itself. Slow for a large part.".into(), schema: json!({"type": "object", "properties": {"store": {"type": "string", "description": "the store's name (needed only when several are added)"}, "channel": {"type": "string", "description": "stable (default), beta or nightly"}}}) }, risk: Risk::Ask, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: CHANNEL_TOOL.into(), description: "Choose which channel this computer takes system components from: stable (tested builds, the default), beta or nightly (the newest builds). Always asks. It changes what components_status shows and components_apply installs; nothing is downloaded or installed by choosing.".into(), schema: json!({"type": "object", "properties": {"channel": {"type": "string", "description": "stable, beta or nightly"}}, "required": ["channel"]}) }, risk: Risk::Ask, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: GH_SET_TOOL.into(), description: "Switch the GitHub releases update source on or off, or change its address (owner/name; the default is the IYAKKI project). Always asks. Nothing is downloaded by changing it.".into(), schema: json!({"type": "object", "properties": {"enabled": {"type": "boolean", "description": "true to look for new releases daily"}, "repo": {"type": "string", "description": "owner/name of the GitHub repository"}}}) }, risk: Risk::Ask, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: GH_CHECK_TOOL.into(), description: "Look at GitHub for a newer IYAKKI release now. Always asks (it contacts GitHub). Downloads only the release list and its signature; a newer release becomes one inbox notice. Never installs.".into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Ask, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: GH_STATUS_TOOL.into(), description: "Say whether the GitHub releases update source is on and which repository it reads. Changes nothing.".into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Safe, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: TOOL.into(), description: "Show what the person's pinned private stores offer for the system components (kernel, boot, base, core, kernel layer) against what is installed, with the plan in plain words: sizes, difference or whole file, restart needed or not, and anything that must be updated first. Reads the stores' signed lists only; never downloads or installs.".into(), schema: json!({"type": "object", "properties": {"channel": {"type": "string", "description": "stable (default), beta or nightly"}}}) }, risk: Risk::Safe, untrusted: false });
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            TOOL => self.status(args),
            APPLY_TOOL => self.apply(args),
            CHANNEL_TOOL => self.set_channel(args),
            GH_STATUS_TOOL => self.gh_status(),
            GH_SET_TOOL => self.gh_set(args),
            GH_CHECK_TOOL => self.backend.github_check(),
            _ => self.inner.call(name, args),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        match name {
            TOOL => "Show the system component status".into(),
            GH_STATUS_TOOL => "Show the GitHub release update setting".into(),
            GH_CHECK_TOOL => "Look at GitHub for a newer IYAKKI release now".into(),
            GH_SET_TOOL => match Self::gh_args(args) {
                (Some(true), _) => "Switch GitHub release updates on".into(),
                (Some(false), _) => "Switch GitHub release updates off".into(),
                (None, Some(r)) => format!("Read IYAKKI releases from GitHub repository {r}"),
                _ => "Change the GitHub release update setting".into(),
            },
            CHANNEL_TOOL => format!("Follow the {} channel for system components", args.get("channel").and_then(Value::as_str).unwrap_or("chosen")),
            APPLY_TOOL => match self.pick(args) {
                Ok((s, c)) => format!("Install the system components from {} (channel {c}); a restart is needed to use them", s.name),
                Err(_) => "Install system components from a store".into(),
            },
            _ => self.inner.describe(name, args),
        }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            TOOL | CHANNEL_TOOL | GH_STATUS_TOOL | GH_SET_TOOL | GH_CHECK_TOOL => None,
            APPLY_TOOL => Some(self.card(args).unwrap_or_else(|e| format!("Cannot install: {e}"))),
            _ => self.inner.preview(name, args),
        }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            TOOL | GH_STATUS_TOOL | GH_CHECK_TOOL => None,
            GH_SET_TOOL => match Self::gh_args(args) {
                (None, None) => Some("say what to change: enabled or repo".into()),
                (_, Some(r)) if !ghrelease::valid_repo(r) => Some("The GitHub address must look like owner/name.".into()),
                _ => None,
            },
            CHANNEL_TOOL => compapply::CHANNELS.iter().all(|c| args.get("channel").and_then(Value::as_str).map(str::trim) != Some(c)).then(|| "choose stable, beta or nightly".to_string()),
            APPLY_TOOL => self.pick(args).err(),
            _ => self.inner.refusal(name, args),
        }
    }

    fn pre_approved(&self, name: &str) -> bool {
        !is_components_tool(name) && self.inner.pre_approved(name)
    }

    fn approved_always(&self, name: &str) -> bool {
        name == TOOL || name == GH_STATUS_TOOL || (!is_components_tool(name) && self.inner.approved_always(name))
    }

    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            APPLY_TOOL => Some("installing system components changes the boot files and the programs the computer starts with, so it asks every time".into()),
            GH_SET_TOOL | GH_CHECK_TOOL => Some("this contacts or reconfigures an outside update source, so it asks every time".into()),
            _ => self.inner.grant_blocker(name, args),
        }
    }
    fn grant_scope(&self, name: &str, args: &Value) -> String {
        self.inner.grant_scope(name, args)
    }
    fn unresolved_work(&self) -> Vec<String> {
        self.inner.unresolved_work()
    }
    fn begin_step(&self) {
        self.inner.begin_step()
    }
    fn should_end_run(&self) -> Option<String> {
        self.inner.should_end_run()
    }
    fn take_diagnosis(&self) -> Option<(String, String)> {
        self.inner.take_diagnosis()
    }
    fn note_external(&self, name: &str, args: &Value, ok: bool) {
        self.inner.note_external(name, args, ok)
    }
    fn take_notes(&self) -> Vec<String> {
        self.inner.take_notes()
    }
    fn jobs_running(&self) -> Vec<String> {
        self.inner.jobs_running()
    }
}

/// The real backend: the stores the person pinned, the recorded versions and the system's egress.
pub struct RealBackend {
    pub svc: Arc<crate::services::Services>,
    /// Whose inbox gets the notice of an install's result (the person signed in; none: no notice, the page still shows the result).
    pub user: Option<String>,
}

impl Backend for RealBackend {
    fn stores(&self) -> Vec<PinnedStore> {
        let cfg = crate::store::Store::for_services(&self.svc).config();
        let mut v: Vec<PinnedStore> = cfg.sources.iter().filter(|s| s.enabled && !s.pin.is_empty() && s.kind == crate::store::catalog::SourceKind::Url).map(|s| PinnedStore { name: s.name.clone(), base: cm::base_of(&s.location), pin: s.pin.clone() }).collect();
        let gh = ghrelease::load(self.svc.dir());
        if gh.enabled {
            // trusted by the key built into the program, not by a pin the person confirmed
            v.push(PinnedStore { name: "GitHub releases".into(), base: format!("{}{}", ghrelease::PREFIX, gh.repo), pin: String::new() });
        }
        v
    }
    fn installed(&self) -> Installed {
        let mut i = crate::store::compinstalled::current(self.svc.dir(), &crate::store::compinstalled::Facts::real());
        i.layers = crate::devmode::patch::effective_layers_at(std::path::Path::new("/"), self.svc.dir());
        i
    }
    fn fetch(&self, store: &PinnedStore) -> Result<Doc, String> {
        comps::fetch_doc(self.svc.quick_upstream().as_ref(), store)
    }
    fn release_apps(&self, store: &PinnedStore) -> Result<Vec<ghrelease::AppRef>, String> {
        ghrelease::fetch_apps_for(self.svc.quick_upstream().as_ref(), &store.base)
    }
    fn apply_release_apps(&self, _store: &PinnedStore, apps: &[ghrelease::AppRef]) -> Vec<String> {
        // The person is the one who approved the card: the Settings page and the chat tool both name them (the tool is offered to administrators only, `wrap_system_tools`; the facet
        // refuses anyone else, H2). A backend with no person at all cannot say who approved, so it updates nothing and says so.
        let Some(user) = self.user.clone() else {
            return vec!["The apps of this release were not updated: no signed-in person approved them here. Update them from the STORE.".into()];
        };
        let st = crate::store::Store::for_services(&self.svc);
        let loaded = st.local_catalogs(&self.svc);
        let fetch = crate::store::catalog::HttpFetch(self.svc.quick_upstream());
        // approving the system update card is an administrator's act (the page checks it); the store's own checks still run for each app
        let policy = iyakki_sec::policy::Role::Admin.template();
        let want: Vec<(String, String)> = apps.iter().map(|a| (a.name.clone(), a.version.clone())).collect();
        let audit = |a: &str, d: &str| ghrelease::audit(self.svc.dir(), a, d);
        let rep = st.update_named(&self.svc, &policy, &user, &loaded, &fetch, &audit, &want, &mut |_| {});
        let mut lines = vec!["Apps of this release:".to_string()];
        lines.extend(rep.summary().lines().map(|l| format!("  {l}")));
        lines
    }
    fn apply_approved(&self, store: &PinnedStore, channel: &str, approval: &Approval) -> Result<Applied, String> {
        let svc = compapply::Svc::real(self.svc.dir());
        // the previous result is no longer the latest word once the next action starts
        compapply::clear_result(self.svc.dir());
        let prepared = (|| {
            let doc = self.fetch(store)?;
            let plan = comps::plan(&doc, &store.name, ghrelease::effective_channel(store, channel), &svc.installed(), self.last_serial(store))?;
            let st = iyakki_proxy::https::download_streamer();
            // a GitHub release names its tag in the document (the blobs are assets of that tag)
            let base = if ghrelease::is_github(&store.base) { doc.id.clone() } else { store.base.clone() };
            compapply::prepare(&svc, &plan, &base, st.as_ref(), None, &mut |_, _, _| {}, &|| false)
        })();
        let (r, before) = match prepared {
            Ok(prep) => (compapply::apply_staged(&svc, &prep, Some(approval)), false),
            Err(e) => (Err(e), true),
        };
        let res = compapply::classify(&store.name, channel, &r, before, crate::clock::now_unix());
        compapply::record_result(&self.svc, self.user.as_deref(), &res);
        r
    }
    fn channel(&self) -> String {
        compapply::channel(self.svc.dir())
    }
    fn set_channel(&self, channel: &str) -> Result<(), String> {
        compapply::set_channel(self.svc.dir(), channel)
    }
    fn approver(&self) -> String {
        "assistant".into()
    }
    fn github_settings(&self) -> Option<ghrelease::Settings> {
        Some(ghrelease::load(self.svc.dir()))
    }
    fn github_set(&self, enabled: Option<bool>, repo: Option<&str>) -> Result<String, String> {
        let s = ghrelease::set(self.svc.dir(), enabled, repo)?;
        Ok(format!("GitHub release updates are {} (from {}).", if s.enabled { "on" } else { "off" }, s.repo))
    }
    fn github_check(&self) -> Result<String, String> {
        let s = ghrelease::load(self.svc.dir());
        if !s.enabled {
            return Err("GitHub release updates are off; switch them on first.".into());
        }
        let key = crate::dlmanifest::builtin_key().ok_or("This build has no release key, so GitHub releases are not trusted.")?;
        let running = crate::relinfo::ReleaseInfo::parse(&std::fs::read_to_string(crate::relinfo::RELEASE_FILE).unwrap_or_default()).version;
        let running = if running.is_empty() { crate::relinfo::VERSION.to_string() } else { running };
        let up = self.svc.quick_upstream();
        match ghrelease::run_check(&self.svc, self.user.as_deref().unwrap_or(""), up.as_ref(), &key, &running)? {
            Some(f) => Ok(format!("IYAKKI {} is available; open Settings, System update to see what changes.", f.release.version)),
            None => Ok("This IYAKKI is up to date with GitHub.".into()),
        }
    }
}

impl RealBackend {
    /// For Settings: ask every pinned store how many parts are newer, remember the answer for the page (`components-last-check.json`).
    pub fn check_all(&self, channel: &str) -> Vec<compapply::StoreLine> {
        let now = crate::clock::now_unix();
        let lines: Vec<compapply::StoreLine> = self
            .stores()
            .iter()
            .map(|s| match self.fetch(s).and_then(|d| comps::plan(&d, &s.name, ghrelease::effective_channel(s, channel), &self.installed(), self.last_serial(s))) {
                Ok(p) => compapply::StoreLine { store: s.name.clone(), newer: p.steps.len(), checked_at: now, error: String::new() },
                Err(e) => compapply::StoreLine { store: s.name.clone(), newer: 0, checked_at: now, error: e.chars().take(120).collect() },
            })
            .collect();
        compapply::save_check(self.svc.dir(), &lines);
        lines
    }
}
