//! The firewall's brain: holds the settings, applies them through a [`Backend`], keeps the 60-second "keep these rules?"
//! promise, refreshes host names, ends expired rules and says plainly whether the machine is protected.
//!
//! Everything it depends on (the kernel, the clock, DNS, the file, the audit log) is a trait, so the tests run it with
//! fakes and a clock they move by hand.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::backend::{Backend, BackendError};
use crate::model::{Config, Kind, Resolved};
use crate::ruleset::{self, Built, Ctx, Packet};
use crate::validate::{check_rule, normalize_host};

/// How long a changed ruleset waits for "Keep" before it is taken back.
pub const CONFIRM_SECS: i64 = 60;
pub const MAX_ADDRS_PER_NAME: usize = 16;
/// A wall clock step forward (beyond the monotonic clock) of at least this many seconds moves the end times of the rules written since boot.
pub const STEP_MIN_SECS: i64 = 120;

pub trait Clock: Send {
    fn now(&self) -> i64;
    /// Seconds on a clock that only runs forward and is not set by the time server (None: this clock has none, so no step is ever detected).
    fn mono(&self) -> Option<i64> {
        None
    }
}

pub trait Resolver: Send {
    fn resolve(&self, name: &str) -> Result<Vec<IpAddr>, String>;
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Saved {
    pub config: Config,
    pub resolved: Resolved,
}

pub trait Store: Send {
    /// `Ok(None)`: nothing saved yet. `Err`: a file that cannot be read (the engine then uses the safe defaults and says so).
    fn load(&self) -> Result<Option<Saved>, String>;
    fn save(&self, s: &Saved) -> Result<(), String>;
}

pub type AuditFn = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// A listener told one word when the firewall changed (F-SDK-7489): `rules`, `status`, `kept` or `reverted`. Never a rule, an address or a name.
pub type ChangeFn = Arc<dyn Fn(&str) + Send + Sync>;

/// The word an audit event of the engine is told to the listener as, or None for an event that changes nothing a screen shows.
/// Why a table: the engine already names every change once, in `note`; the words are the values of the app event `firewall.changed`.
fn changed_word(event: &str) -> Option<&'static str> {
    match event {
        "firewall.apply" => Some("rules"),
        "firewall.keep" => Some("kept"),
        "firewall.revert" => Some("reverted"),
        "firewall.disable" | "firewall.apply_failed" | "firewall.disable_failed" => Some("status"),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// Switched off by the administrator.
    Off,
    /// The boot parameter `iyakki.firewall=off` skipped the rules for this boot.
    OffThisBoot,
    On,
    /// Applied, waiting for Keep.
    Pending { secs_left: i64 },
    /// Wanted but not in force: said in red.
    NotProtected(String),
    /// The kernel cannot do it.
    Unavailable(String),
}

impl Status {
    pub fn headline(&self) -> &'static str {
        match self {
            Status::Off | Status::OffThisBoot => "OFF",
            Status::On | Status::Pending { .. } => "ON",
            Status::NotProtected(_) | Status::Unavailable(_) => "NOT PROTECTED",
        }
    }
    pub fn protected(&self) -> bool {
        matches!(self, Status::On | Status::Pending { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleState {
    Active,
    Disabled,
    Expired,
    /// A name with no address yet.
    WaitingForDns,
    Invalid(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostView {
    pub name: String,
    pub addrs: Vec<IpAddr>,
    pub last_ok: Option<i64>,
    pub warning: Option<String>,
}

#[derive(Clone, Debug)]
pub struct View {
    pub status: Status,
    pub config: Config,
    pub rule_states: Vec<(u32, RuleState)>,
    pub hosts: Vec<HostView>,
    pub warnings: Vec<String>,
    pub ssh_boot: bool,
    pub last_error: Option<String>,
    pub events: Vec<String>,
}

struct Pending {
    deadline: i64,
    previous: Config,
}

pub struct Engine {
    backend: Box<dyn Backend>,
    clock: Box<dyn Clock>,
    resolver: Box<dyn Resolver>,
    store: Box<dyn Store>,
    audit: Option<AuditFn>,
    /// Told one word at each change (`set_on_change`): the core turns it into the app event `firewall.changed`.
    on_change: Option<ChangeFn>,
    /// Audit events made before a sink was set.
    backlog: Vec<(String, String)>,
    ctx: Ctx,
    /// The settings in force (maybe not yet confirmed).
    cfg: Config,
    committed: Config,
    resolved: Resolved,
    warnings: BTreeMap<String, String>,
    pending: Option<Pending>,
    /// Is our table in the kernel?
    installed: bool,
    status: Status,
    last_error: Option<String>,
    boot_off: bool,
    next_refresh: i64,
    /// Earliest `expires` among applied rules (0: none).
    next_expiry: i64,
    events: Vec<String>,
    load_note: Option<String>,
    /// Look new names up inside `propose` (tests); the real service does it in its own thread.
    pub sync_dns: bool,
    booted: bool,
    /// The last apply failed in the outgoing step (the input table was already in place).
    out_failed: bool,
    /// Set in the UI program: the engine then only MIRRORS the core's own (see [`crate::remote`]); every change goes to the core and the answer is the new state.
    remote: Option<Arc<dyn crate::remote::FirewallApi>>,
    /// The wall and monotonic readings at the last look (`i64::MIN`: none yet), for [`Engine::sync_clock`].
    seen: (i64, i64),
    /// Rule id -> end time, for the rules whose end time this process wrote.
    written: BTreeMap<u32, i64>,
}

impl Engine {
    pub fn new(backend: Box<dyn Backend>, clock: Box<dyn Clock>, resolver: Box<dyn Resolver>, store: Box<dyn Store>) -> Engine {
        let mut e = Engine {
            backend,
            clock,
            resolver,
            store,
            audit: None,
            on_change: None,
            backlog: Vec::new(),
            ctx: Ctx::default(),
            cfg: Config::default(),
            committed: Config::default(),
            resolved: Resolved::default(),
            warnings: BTreeMap::new(),
            pending: None,
            installed: false,
            status: Status::Off,
            last_error: None,
            boot_off: false,
            next_refresh: 0,
            next_expiry: 0,
            events: Vec::new(),
            load_note: None,
            sync_dns: true,
            booted: false,
            out_failed: false,
            remote: None,
            seen: (0, i64::MIN),
            written: BTreeMap::new(),
        };
        if let Some(m) = e.clock.mono() {
            e.seen = (e.clock.now(), m);
        }
        match e.store.load() {
            Ok(Some(s)) => {
                e.cfg = s.config.clone();
                e.committed = s.config;
                e.resolved = s.resolved;
            }
            Ok(None) => {}
            Err(err) => e.load_note = Some(format!("The saved firewall settings could not be read ({err}); the safe defaults are used: everything incoming is blocked.")),
        }
        e
    }

    /// Make this engine the UI program's mirror of the core's firewall: nothing is applied here, every change goes to `r` (the core), and the state
    /// the core answers is what the pages read. Nothing is put in the kernel or in the settings file by this engine.
    pub fn set_remote(&mut self, r: Arc<dyn crate::remote::FirewallApi>) {
        self.remote = Some(r);
        self.booted = false;
    }

    /// True for the mirror of the core's firewall (the UI program).
    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// The firewall as the core's answer says it is (the mirror's only way to learn): the settings, the addresses of the names, the rules in force
    /// and the status are replaced, the pages then read them as they would an engine of their own. A state of another version is refused in words.
    pub fn load_state(&mut self, s: crate::remote::State) -> Result<(), String> {
        if s.version != crate::remote::STATE_VERSION {
            return Err(format!("The core describes its firewall in version {}, this program reads version {}; update IYAKKI so both are the same.", s.version, crate::remote::STATE_VERSION));
        }
        self.committed = s.pending.as_ref().map_or_else(|| s.cfg.clone(), |p| p.1.clone());
        self.cfg = s.cfg;
        self.resolved = s.resolved;
        self.warnings = s.warnings;
        self.pending = s.pending.map(|(deadline, previous)| Pending { deadline, previous });
        self.installed = s.installed;
        self.status = s.status;
        self.last_error = s.last_error;
        self.boot_off = s.boot_off;
        self.events = s.events;
        self.ctx = s.ctx;
        self.booted = s.booted;
        Ok(())
    }

    /// What this engine is, as data (the core answers the UI program's mirror with it).
    pub fn state(&self) -> crate::remote::State {
        crate::remote::State {
            version: crate::remote::STATE_VERSION,
            cfg: self.cfg.clone(),
            resolved: self.resolved.clone(),
            warnings: self.warnings.clone(),
            pending: self.pending.as_ref().map(|p| (p.deadline, p.previous.clone())),
            installed: self.installed,
            status: self.status.clone(),
            last_error: self.last_error.clone(),
            boot_off: self.boot_off,
            events: self.events.clone(),
            ctx: self.ctx.clone(),
            booted: self.booted,
        }
    }

    /// The mirror takes the core's answer to a change: the new state, or the core's refusal in the core's words.
    fn mirrored(&mut self, answer: Result<crate::remote::State, String>) -> Result<(), String> {
        answer.and_then(|s| self.load_state(s))
    }

    /// The mirror's note that the core could not be asked (shown by the page as the last error).
    pub fn mirror_failed(&mut self, why: &str) {
        if self.booted {
            self.last_error = Some(format!("The core's firewall could not be read just now ({why}); what is shown is the last state it gave."));
        } else {
            self.status = Status::Unavailable(format!("The firewall is kept by the core of IYAKKI and has not been read from it yet ({why})."));
        }
    }

    pub fn set_audit(&mut self, f: AuditFn) {
        for (ev, d) in self.backlog.drain(..) {
            f(&ev, &d);
        }
        self.audit = Some(f);
    }

    /// Tell `f` one word whenever the rules, the status or the Keep/Undo countdown change (F-SDK-7489). To remove: delete this and `changed_word`.
    pub fn set_on_change(&mut self, f: ChangeFn) {
        self.on_change = Some(f);
    }

    fn note(&mut self, event: &str, detail: &str) {
        if let (Some(f), Some(w)) = (&self.on_change, changed_word(event)) {
            f(w);
        }
        let line = format!("{} {event} {detail}", self.clock.now());
        self.events.push(line);
        if self.events.len() > 50 {
            self.events.remove(0);
        }
        match &self.audit {
            Some(f) => f(event, detail),
            None => self.backlog.push((event.to_string(), detail.to_string())),
        }
    }

    /// Facts about the machine (kernel command line, IPv6, cloud mode, web port). Changing them re-applies.
    pub fn set_ctx(&mut self, ctx: Ctx) {
        self.ctx = ctx;
    }

    /// KI-19605: a machine whose clock is wrong at boot (the clock floor, a dead battery) writes rule end times in the OLD time frame; when the time
    /// server sets the clock a day or two forward, those rules would be over at once and the developer port closes although the page lists the rule.
    /// A forward step of the wall clock that the monotonic clock did not make is therefore added to the end time of every rule WRITTEN BY THIS PROCESS
    /// (rules saved by an earlier boot were written in the right time frame and stay as they are). The rule then lasts as long as it was meant to.
    /// Backward steps and steps under [`STEP_MIN_SECS`] (ordinary drift and small corrections) change nothing. Nothing here makes a rule last longer than
    /// the real time it was given, so the firewall default is not weakened.
    pub fn sync_clock(&mut self) {
        if self.remote.is_some() {
            return;
        }
        let (wall, Some(mono)) = (self.clock.now(), self.clock.mono()) else { return };
        let (lw, lm) = self.seen;
        self.seen = (wall, mono);
        if lm == i64::MIN {
            return;
        }
        let step = (wall - lw) - (mono - lm);
        if step < STEP_MIN_SECS {
            return;
        }
        let mut moved = 0;
        let ids: Vec<(u32, i64)> = self.written.iter().map(|(a, b)| (*a, *b)).collect();
        for (id, exp) in ids {
            let mut shift = |c: &mut Config| {
                for r in c.rules.iter_mut().filter(|r| r.id == id && r.expires == exp) {
                    r.expires = exp + step;
                }
            };
            shift(&mut self.cfg);
            shift(&mut self.committed);
            if let Some(p) = self.pending.as_mut() {
                shift(&mut p.previous);
            }
            self.written.insert(id, exp + step);
            moved += 1;
        }
        self.note("firewall.clock_step", &format!("the clock moved {step} s forward at once; the end time of {moved} rules written before it moved with it"));
        if moved > 0 && self.cfg.enabled && !self.boot_off {
            self.apply_and_report("firewall.clock_step");
            if self.pending.is_none() {
                self.persist();
            }
        }
    }

    /// Remember the end times this process wrote (see [`Engine::sync_clock`]): a rule that is new or whose end time changed against `before`.
    fn note_written(&mut self, before: &Config) {
        let ids: Vec<u32> = self.cfg.rules.iter().map(|r| r.id).collect();
        self.written.retain(|id, _| ids.contains(id));
        for r in self.cfg.rules.iter().filter(|r| r.expires != 0) {
            if self.written.get(&r.id) == Some(&r.expires) {
                continue;
            }
            let unchanged = before.rules.iter().any(|o| o.id == r.id && o.expires == r.expires && o.value == r.value) && !self.written.contains_key(&r.id);
            if !unchanged {
                self.written.insert(r.id, r.expires);
            }
        }
    }

    /// The engine's clock (unix seconds).
    pub fn now(&self) -> i64 {
        self.clock.now()
    }

        pub fn ctx(&self) -> &Ctx {
        &self.ctx
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn resolved(&self) -> &Resolved {
        &self.resolved
    }

    fn build(&self) -> Result<Built, String> {
        let mut ctx = self.ctx.clone();
        ctx.now = self.clock.now();
        ruleset::build(&self.cfg, &self.resolved, &ctx)
    }

    /// Put the settings in `self.cfg` into the kernel (or take the table out when off).
    /// The outgoing, forwarding and NAT tables follow the settings: in place when both the firewall and the outgoing part are on,
    /// else taken out. Runs after the input table, so a failure here leaves the input rules as they were applied.
    fn apply_outgoing(&mut self) -> Result<(), String> {
        let specs = if self.cfg.enabled { crate::outbound::to_table_specs_resolved(&self.cfg.outgoing, &self.resolved)? } else { Vec::new() };
        match self.backend.replace_out(&specs) {
            Ok(()) => Ok(()),
            Err(BackendError::Unavailable(m)) | Err(BackendError::Failed(m)) => {
                self.out_failed = true;
                Err(format!("The outgoing rules could not be applied: {m}"))
            }
        }
    }

    fn apply_current(&mut self) -> Result<(), String> {
        self.out_failed = false;
        if !self.cfg.enabled {
            return match self.backend.remove() {
                Ok(()) => {
                    self.installed = false;
                    self.next_expiry = 0;
                    self.apply_outgoing()
                }
                Err(e) => Err(e.to_string()),
            };
        }
        let built = self.build()?;
        self.next_expiry = self.cfg.rules.iter().filter(|r| r.enabled && r.expires > self.clock.now()).map(|r| r.expires).min().unwrap_or(0);
        match self.backend.replace(&built.ruleset) {
            Ok(()) => {
                self.installed = true;
                self.apply_outgoing()
            }
            Err(BackendError::Unavailable(m)) => {
                self.status = Status::Unavailable(m.clone());
                Err(m)
            }
            Err(BackendError::Failed(m)) => Err(m),
        }
    }

    fn refresh_status(&mut self) {
        let now = self.clock.now();
        if let Status::Unavailable(_) = self.status {
            if self.installed || !self.cfg.enabled {
                self.status = Status::Off;
            } else {
                return;
            }
        }
        self.status = if self.boot_off && !self.installed {
            Status::OffThisBoot
        } else if !self.cfg.enabled && !self.installed {
            Status::Off
        } else if let Some(p) = &self.pending {
            Status::Pending { secs_left: (p.deadline - now).max(0) }
        } else if self.installed {
            Status::On
        } else {
            Status::NotProtected(self.last_error.clone().unwrap_or_else(|| "the rules are not in the kernel".into()))
        };
    }

    /// Boot: apply the saved settings unless the kernel command line says `iyakki.firewall=off`.
    pub fn boot(&mut self, firewall_off: bool) {
        if self.remote.is_some() {
            return; // the core boots its own engine
        }
        self.booted = true;
        if let Some(n) = self.load_note.take() {
            self.note("firewall.settings_unreadable", &n);
            self.last_error = Some(n);
        }
        if firewall_off {
            self.boot_off = true;
            self.note("firewall.boot_skipped", "iyakki.firewall=off on the kernel command line: no rules this boot");
            self.refresh_status();
            return;
        }
        self.apply_and_report("firewall.boot");
    }

    fn apply_and_report(&mut self, event: &str) {
        match self.apply_current() {
            Ok(()) => {
                self.last_error = None;
                if self.cfg.enabled {
                    let n = self.build().map(|b| b.ruleset.rules.len()).unwrap_or(0);
                    self.note(event, &format!("{n} rules in force"));
                } else {
                    self.note(event, "firewall is off");
                }
            }
            Err(e) => {
                self.last_error = Some(e.clone());
                self.note("firewall.apply_failed", &e);
            }
        }
        self.refresh_status();
    }

    /// The network came up or changed: look the names up again and apply again (an address may have appeared).
    pub fn network_changed(&mut self) {
        if self.remote.is_some() {
            return;
        }
        self.next_refresh = 0;
        if self.cfg.enabled && !self.boot_off {
            self.apply_and_report("firewall.network");
        }
    }

    /// Validate `new` completely; nothing is changed.
    pub fn check(&self, new: &Config) -> Result<(), String> {
        if new.rules.len() > crate::model::MAX_RULES {
            return Err(format!("At most {} rules.", crate::model::MAX_RULES));
        }
        for r in &new.rules {
            check_rule(r).map_err(|e| format!("Rule {} ({}): {e}", r.id, r.value))?;
        }
        crate::outbound::check(&new.outgoing)?;
        let mut ctx = self.ctx.clone();
        ctx.now = self.clock.now();
        ruleset::build(new, &self.resolved, &ctx).map(|_| ())
    }

    /// Apply changed settings and start the 60-second confirmation. Turning the firewall off or changing nothing in the
    /// rules needs no confirmation.
    pub fn propose(&mut self, new: Config, who: &str) -> Result<(), String> {
        self.check(&new)?;
        if let Some(r) = self.remote.clone() {
            return self.mirrored(r.propose(who, new));
        }
        self.sync_clock();
        let baseline = self.pending.as_ref().map_or_else(|| self.committed.clone(), |p| p.previous.clone());
        let was = std::mem::replace(&mut self.cfg, new);
        // names in the new rules that have no address yet are looked up now
        self.refresh_dns_for_missing();
        let was_installed = self.installed;
        self.boot_off = false;
        if let Err(e) = self.apply_current() {
            // the kernel kept what it had (the change is atomic)
            self.cfg = was;
            if self.out_failed {
                // the input table took the new settings before the outgoing step failed: put the old ones back
                let _ = self.apply_current();
            }
            self.last_error = Some(e.clone());
            self.note("firewall.apply_failed", &format!("{who}: {e}"));
            self.refresh_status();
            return Err(e);
        }
        let _ = was_installed;
        self.note_written(&was);
        self.last_error = None;
        if !self.cfg.enabled || self.cfg == baseline {
            self.pending = None;
            self.committed = self.cfg.clone();
            self.persist();
            self.note(if self.cfg.enabled { "firewall.apply" } else { "firewall.disable" }, &format!("{who}: {}", if self.cfg.enabled { "no change" } else { "turned off" }));
        } else {
            self.pending = Some(Pending { deadline: self.clock.now() + CONFIRM_SECS, previous: baseline });
            self.note("firewall.apply", &format!("{who}: {} rules, {} presets; waiting {CONFIRM_SECS} s for Keep", self.cfg.rules.len(), self.cfg.presets.len()));
        }
        self.refresh_status();
        Ok(())
    }

    fn persist(&mut self) {
        let s = Saved { config: self.committed.clone(), resolved: self.resolved.clone() };
        if let Err(e) = self.store.save(&s) {
            self.last_error = Some(format!("could not save the firewall settings: {e}"));
            self.note("firewall.save_failed", &e);
        }
    }

    /// "Keep": the new rules stay and are saved.
    pub fn keep(&mut self, who: &str) -> Result<(), String> {
        if let Some(r) = self.remote.clone() {
            return self.mirrored(r.keep(who));
        }
        if self.pending.take().is_none() {
            return Err("There is nothing waiting to be kept.".into());
        }
        self.committed = self.cfg.clone();
        self.persist();
        self.note("firewall.keep", who);
        self.refresh_status();
        Ok(())
    }

    /// "Revert" (or the timeout): the last kept settings are put back.
    /// "Revert" by a person (the UI program names who: the core holds the call to the account signed in).
    pub fn revert_by(&mut self, who: &str, why: &str) -> Result<(), String> {
        if let Some(r) = self.remote.clone() {
            return self.mirrored(r.revert(who, why));
        }
        self.revert(why)
    }

    pub fn revert(&mut self, why: &str) -> Result<(), String> {
        if self.remote.is_some() {
            return Err("The firewall is the core's: a revert names the person who asks (`revert_by`).".into());
        }
        let Some(p) = self.pending.take() else { return Err("There is nothing to revert.".into()) };
        self.cfg = p.previous;
        self.apply_and_report("firewall.revert");
        self.note("firewall.revert", why);
        Ok(())
    }

    /// The emergency switch: remove our table and keep the firewall off until it is switched on again.
    pub fn disable_now(&mut self, who: &str) -> Result<(), String> {
        if let Some(r) = self.remote.clone() {
            return self.mirrored(r.disable_now(who));
        }
        self.pending = None;
        let mut c = self.cfg.clone();
        c.enabled = false;
        self.cfg = c;
        match self.apply_current() {
            Ok(()) => {
                self.committed = self.cfg.clone();
                self.persist();
                self.last_error = None;
                self.note("firewall.disable", &format!("{who}: emergency off"));
                self.refresh_status();
                Ok(())
            }
            Err(e) => {
                self.last_error = Some(e.clone());
                self.note("firewall.disable_failed", &e);
                self.refresh_status();
                Err(e)
            }
        }
    }

    /// Run the timers. Call every few seconds.
    pub fn tick(&mut self) {
        if self.remote.is_some() {
            return; // the core's own engine keeps the timers
        }
        self.sync_clock();
        let now = self.clock.now();
        if let Some(p) = &self.pending {
            if now >= p.deadline {
                let _ = self.revert("not confirmed within 60 seconds");
                return;
            }
        }
        if self.boot_off || !self.cfg.enabled {
            self.refresh_status();
            return;
        }
        if self.next_expiry != 0 && now >= self.next_expiry {
            self.apply_and_report("firewall.expire");
        }
        if self.sync_dns && self.cfg.enabled && now >= self.next_refresh && !self.cfg.host_names().is_empty() {
            self.refresh_dns(false);
        }
        self.refresh_status();
    }

    fn refresh_dns_for_missing(&mut self) {
        if !self.sync_dns {
            return;
        }
        let missing: Vec<String> = self.cfg.host_names().into_iter().filter(|n| !self.resolved.addrs.contains_key(n)).collect();
        if !missing.is_empty() {
            let now = self.clock.now();
            self.next_refresh = now + i64::from(self.cfg.refresh_minutes.clamp(1, 1440)) * 60;
        }
        for n in missing {
            self.lookup(&n);
        }
    }

    /// One lookup with the engine's own resolver. Returns true if the stored addresses changed.
    fn lookup(&mut self, name: &str) -> bool {
        let r = self.resolver.resolve(name);
        self.record_lookup(name, r)
    }

    /// Store the answer of a lookup (made by the caller, outside any lock). Returns true if the addresses changed.
    pub fn record_lookup(&mut self, name: &str, answer: Result<Vec<IpAddr>, String>) -> bool {
        let now = self.clock.now();
        match answer {
            Ok(mut a) if !a.is_empty() => {
                a.retain(|x| !x.is_unspecified() && !x.is_multicast());
                a.sort();
                a.dedup();
                a.truncate(MAX_ADDRS_PER_NAME);
                if a.is_empty() {
                    self.warnings.insert(name.to_string(), "the name resolved only to addresses that cannot be used".into());
                    return false;
                }
                self.warnings.remove(name);
                self.resolved.at.insert(name.to_string(), now);
                let changed = self.resolved.addrs.get(name) != Some(&a);
                self.resolved.addrs.insert(name.to_string(), a);
                changed
            }
            Ok(_) => {
                self.warnings.insert(name.to_string(), "the name has no address; the last good addresses are kept".into());
                false
            }
            Err(e) => {
                let kept = self.resolved.addrs.contains_key(name);
                self.warnings.insert(name.to_string(), format!("lookup failed ({e}){}", if kept { "; the last good addresses are kept" } else { "; no address yet, so this rule allows nothing" }));
                false
            }
        }
    }

    /// Names whose lookup is due (the service looks them up outside its lock and hands the answers to [`Engine::finish_dns`]).
    pub fn dns_due(&self) -> Vec<String> {
        if !self.cfg.enabled || self.boot_off {
            return Vec::new();
        }
        let missing: Vec<String> = self.cfg.host_names().into_iter().filter(|n| !self.resolved.addrs.contains_key(n)).collect();
        if self.clock.now() >= self.next_refresh {
            self.cfg.host_names()
        } else {
            missing
        }
    }

    /// The answers for names from [`Engine::dns_due`].
    pub fn finish_dns(&mut self, answers: Vec<(String, Result<Vec<IpAddr>, String>)>) {
        let now = self.clock.now();
        self.next_refresh = now + i64::from(self.cfg.refresh_minutes.clamp(1, 1440)) * 60;
        let mut changed = Vec::new();
        for (n, a) in answers {
            if self.cfg.host_names().contains(&n) && self.record_lookup(&n, a) {
                changed.push(n);
            }
        }
        self.after_dns(changed, false);
    }

    fn after_dns(&mut self, changed: Vec<String>, force: bool) {
        let used = self.cfg.host_names();
        self.resolved.addrs.retain(|k, _| used.contains(k));
        self.resolved.at.retain(|k, _| used.contains(k));
        self.warnings.retain(|k, _| used.contains(k));
        if !changed.is_empty() && self.cfg.enabled && !self.boot_off {
            self.apply_and_report("firewall.dns");
            self.note("firewall.dns_changed", &changed.join(","));
        }
        if !changed.is_empty() || force {
            self.persist();
        }
    }

    /// Look all names up now (with the engine's resolver); apply again if an answer changed.
    pub fn refresh_dns(&mut self, force: bool) {
        let now = self.clock.now();
        self.next_refresh = now + i64::from(self.cfg.refresh_minutes.clamp(1, 1440)) * 60;
        let mut changed: Vec<String> = Vec::new();
        for n in self.cfg.host_names() {
            if self.lookup(&n) {
                changed.push(n);
            }
        }
        self.after_dns(changed, force);
    }

    /// Ask for a new look-up of all names at the next opportunity.
    pub fn request_dns_refresh(&mut self) {
        self.next_refresh = 0;
    }

    /// Like [`Engine::request_dns_refresh`], by a named person: the mirror asks the core, which looks the names up again at its next beat.
    pub fn request_dns_refresh_by(&mut self, who: &str) -> Result<(), String> {
        match self.remote.clone() {
            Some(r) => r.refresh_dns(who),
            None => {
                self.request_dns_refresh();
                Ok(())
            }
        }
    }

    pub fn counters(&mut self) -> Option<(u64, u64)> {
        if let Some(r) = &self.remote {
            return r.counters();
        }
        if !self.installed {
            return None;
        }
        self.backend.counters().ok()
    }

    /// What each counted rule (a rule of the page, a preset) has let in since the rules were last applied, newest settings first
    /// as they stand in the chain. Empty when the firewall is not in force or the kernel cannot say.
    pub fn rule_counts(&mut self) -> Vec<ruleset::RuleCount> {
        if let Some(r) = &self.remote {
            return r.rule_counts();
        }
        if !self.installed {
            return Vec::new();
        }
        let Ok(b) = self.build() else { return Vec::new() };
        match self.backend.rule_counters() {
            Ok(c) => ruleset::rule_counts(&b.ruleset, &c),
            Err(_) => Vec::new(),
        }
    }

    /// Would a new connection from `src` to `port` (tcp) get in? True when the firewall is not in force.
    pub fn would_allow_tcp(&self, src: IpAddr, port: u16) -> bool {
        if !self.installed {
            return true;
        }
        match self.build() {
            Ok(b) => ruleset::eval(&b.ruleset, &Packet::new_tcp("eth0", src, port)),
            Err(_) => false,
        }
    }

    pub fn view(&self) -> View {
        let now = self.clock.now();
        let built = self.build().ok();
        let mut states = Vec::new();
        for r in &self.cfg.rules {
            let s = if !r.enabled {
                RuleState::Disabled
            } else if r.expires != 0 && r.expires <= now {
                RuleState::Expired
            } else {
                match check_rule(r) {
                    Err(e) => RuleState::Invalid(e),
                    Ok(_) if r.kind == Kind::Host && self.resolved.addrs.get(&normalize_host(&r.value)).is_none_or(|a| a.is_empty()) => RuleState::WaitingForDns,
                    Ok(_) => RuleState::Active,
                }
            };
            states.push((r.id, s));
        }
        let hosts = self
            .cfg
            .host_names()
            .into_iter()
            .map(|n| HostView { addrs: self.resolved.addrs.get(&n).cloned().unwrap_or_default(), last_ok: self.resolved.at.get(&n).copied(), warning: self.warnings.get(&n).cloned(), name: n })
            .collect();
        let mut warnings: Vec<String> = Vec::new();
        if let Some(b) = &built {
            warnings.extend(b.problems.iter().map(|(i, e)| format!("Rule {i}: {e}")));
        }
        for r in self.cfg.rules.iter().filter(|r| r.enabled) {
            if let Ok(p) = check_rule(r) {
                for w in p.warnings.iter().filter(|w| !w.starts_with("A name is only")) {
                    warnings.push(format!("Rule {}: {w}", r.id));
                }
            }
        }
        View { status: self.shown_status(), config: self.cfg.clone(), rule_states: states, hosts, warnings, ssh_boot: self.ctx.ssh_boot, last_error: self.last_error.clone(), events: self.events.clone() }
    }

    /// Has boot applied (or skipped) the rules in this process? A window on someone else's computer never does.
    pub fn managed(&self) -> bool {
        self.booted
    }

    pub fn status(&self) -> Status {
        self.shown_status()
    }

    /// The status, with the seconds left of a waiting change counted down on this side between two answers of the core (a mirror only).
    fn shown_status(&self) -> Status {
        match (&self.status, &self.pending, self.remote.is_some()) {
            (Status::Pending { .. }, Some(p), true) => Status::Pending { secs_left: (p.deadline - self.clock.now()).max(0) },
            _ => self.status.clone(),
        }
    }

    /// The ruleset as nft-like text (for the page).
    pub fn ruleset_text(&self) -> String {
        match self.build() {
            Ok(b) => b.ruleset.to_text(),
            Err(e) => format!("# {e}\n"),
        }
    }
}
