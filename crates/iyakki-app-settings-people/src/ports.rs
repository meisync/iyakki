//! The ports of the `people` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Cloud mode, Cloud access,
//! Notifications, Matrix account and Announce pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real
//! implementation of each trait is the shell adapter's, over the same functions the classic pages called (so the policy, the roles model, the inbox and the audit
//! log are the old pages' own). Plain types only.
//!
//! A Matrix password or access token travels only as a [`Secret`]: stars in `Debug`, overwritten when dropped, never part of an audit line, a status sentence or
//! a drawn frame. Work that takes time (signing in to the Matrix server, a test message) is started with one call and read with a polled call.

use std::sync::{Arc, Mutex};

/// A typed secret: stars in `Debug`, overwritten when dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut b = std::mem::take(&mut self.0).into_bytes();
        for x in b.iter_mut() {
            *x = 0;
        }
    }
}

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    /// The person is an administrator.
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// A shared list of audit lines (the fakes keep them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn refused(r: &Arc<Mutex<Option<String>>>) -> Result<(), String> {
    lock(r).clone().map_or(Ok(()), Err)
}

/// What a change did: the sentence for the person and the audit line the panel writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub said: String,
    pub action: String,
    pub detail: String,
}

macro_rules! mem_area {
    ($t:ident) => {
        impl AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.admin
            }
            fn audit(&self, a: &str, d: &str) {
                lock(&self.audit).push((a.into(), d.into()));
            }
        }
        impl $t {
            pub fn audited(&self) -> Vec<(String, String)> {
                lock(&self.audit).clone()
            }
        }
    };
}

// ---- Cloud mode ---------------------------------------------------------------------------------------------------------------------------

/// What the Cloud mode page says: the setting, what the shell decided and why, what is hidden, and the AI hardware lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFacts {
    /// "Automatic", "On" or "Off".
    pub setting: String,
    /// A window on someone's computer is always desktop mode: the sentence that says so.
    pub window_why: Option<String>,
    pub on: bool,
    pub why: String,
    pub hidden_apps: Vec<String>,
    pub hidden_pages: Vec<String>,
    pub hidden_rows: Vec<String>,
    pub fn_keys_off: bool,
    /// One line about this machine's AI hardware.
    pub ai_summary: String,
    pub show_all_ai: bool,
}

pub trait CloudPort: AreaPort {
    fn facts(&self) -> CloudFacts;
    /// Go to the next setting (Automatic, On, Off); its label.
    fn next_setting(&self) -> Result<String, String>;
    /// F-SDK-9811: choose one setting by its label ("Automatic", "On", "Off"). The default goes round with [`CloudPort::next_setting`] until it is the one
    /// asked for (three steps at most), so a port that only knows "the next" still serves the drop-down.
    fn set_setting(&self, label: &str) -> Result<String, String> {
        for _ in 0..3 {
            let now = self.next_setting()?;
            if now.eq_ignore_ascii_case(label) {
                return Ok(now);
            }
        }
        Err(format!("There is no cloud mode called {label}."))
    }
    fn set_show_all_ai(&self, on: bool) -> Result<(), String>;
}

struct CloudInner {
    setting: usize,
    show_ai: bool,
}

#[derive(Clone)]
pub struct MemCloud {
    inner: Arc<Mutex<CloudInner>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    pub window: bool,
    admin: bool,
}

const SETTINGS: [&str; 3] = ["Automatic", "On", "Off"];

impl MemCloud {
    pub fn new(admin: bool) -> MemCloud {
        MemCloud { inner: Arc::new(Mutex::new(CloudInner { setting: 0, show_ai: false })), audit: Default::default(), refuse: Default::default(), window: false, admin }
    }
    pub fn windowed(admin: bool) -> MemCloud {
        MemCloud { window: true, ..MemCloud::new(admin) }
    }
    pub fn setting(&self) -> String {
        SETTINGS[lock(&self.inner).setting].to_string()
    }
    pub fn show_ai(&self) -> bool {
        lock(&self.inner).show_ai
    }
}

mem_area!(MemCloud);

impl CloudPort for MemCloud {
    fn facts(&self) -> CloudFacts {
        let g = lock(&self.inner);
        let on = g.setting == 1;
        CloudFacts {
            setting: SETTINGS[g.setting].into(),
            window_why: self.window.then(|| "Window mode is always desktop mode.".to_string()),
            on,
            why: if on { "The setting is On.".into() } else { "Desktop mode.".into() },
            hidden_apps: if on { vec!["Camera".into(), "Radio".into()] } else { Vec::new() },
            hidden_pages: if on { vec!["sound".into(), "display".into()] } else { Vec::new() },
            hidden_rows: Vec::new(),
            fn_keys_off: on,
            ai_summary: "8 cores, 16 GiB, no GPU".into(),
            show_all_ai: g.show_ai,
        }
    }
    fn next_setting(&self) -> Result<String, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        g.setting = (g.setting + 1) % SETTINGS.len();
        Ok(SETTINGS[g.setting].into())
    }
    fn set_show_all_ai(&self, on: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.inner).show_ai = on;
        Ok(())
    }
}

// ---- Cloud access (roles) -----------------------------------------------------------------------------------------------------------------

/// A role in the tenant (the later, the more).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TRole {
    Member,
    Admin,
    Owner,
}

impl TRole {
    pub fn word(self) -> &'static str {
        match self {
            TRole::Owner => "owner",
            TRole::Admin => "admin",
            TRole::Member => "member",
        }
    }
}

/// A role in a namespace (the later, the more).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NRole {
    Viewer,
    Editor,
    Admin,
}

impl NRole {
    pub fn word(self) -> &'static str {
        match self {
            NRole::Admin => "admin",
            NRole::Editor => "editor",
            NRole::Viewer => "viewer",
        }
    }
}

/// A namespace this account may see: its role there (`None`: the name only, not joined) and, when it is one of them, the members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NsView {
    pub name: String,
    pub role: Option<NRole>,
    pub members: Vec<(String, NRole)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RolesView {
    pub me: String,
    /// This account's role in the tenant (`None`: not a member).
    pub mine: Option<TRole>,
    /// The tenant members (the page shows them to owners and administrators only).
    pub tenant: Vec<(String, TRole)>,
    pub namespaces: Vec<NsView>,
}

/// A change of the lists, made as the signed-in account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RolesOp {
    AddTenant(String, TRole),
    RemoveTenant(String),
    AddNamespace(String),
    DeleteNamespace(String),
    AddNsMember { ns: String, name: String, role: NRole },
    RemoveNsMember { ns: String, name: String },
}

/// What a change did: its sentence, and whether the audit trail could not be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub change: String,
    pub trail_error: Option<String>,
}

/// Why a change did not go through: the model refused it (shown as it is), or the lists could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RolesErr {
    Refused(String),
    Failed(String),
}

pub trait CloudRolesPort: AreaPort {
    /// The lists (`None` when the machine has none yet).
    fn load(&self) -> Result<Option<RolesView>, String>;
    /// The first owner of this machine's tenant: once, while there is no file. The name made the owner and the sentence of the change.
    fn make_owner(&self) -> Result<(String, String), String>;
    fn apply(&self, op: RolesOp) -> Result<Applied, RolesErr>;
    /// The audit trail lines, latest last. An empty list means there are none yet; a trail that could not be read is [`CloudRolesPort::trail_unreadable`].
    fn trail(&self) -> Vec<String>;
    /// F-SDK-7498: why the audit trail could not be read, when it could not (a missing file is no error: there is no trail yet). Additive: a port that
    /// never fails to read says nothing. To remove: delete this method and the line the page draws from it.
    fn trail_unreadable(&self) -> Option<String> {
        None
    }
    /// One line about which cryptography keeps the shared vault.
    fn vault_line(&self) -> String;
    /// Check what was typed for the shared vault's provider; the question to ask before it is saved. A value that looks like a token is refused.
    fn vault_check(&self, text: &str) -> Result<String, String>;
    /// Save the checked setting.
    fn vault_save(&self, text: &str) -> Result<Done, String>;
}

struct RolesInner {
    view: Option<RolesView>,
    trail: Vec<String>,
    trail_error: Option<String>,
    vault: Vec<String>,
}

#[derive(Clone)]
pub struct MemRoles {
    inner: Arc<Mutex<RolesInner>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

impl MemRoles {
    /// The signed-in account `amy` is the owner; `ops` the tenant has `bob` (member) and a namespace `docs` amy is in.
    pub fn new(admin: bool) -> MemRoles {
        let view = RolesView {
            me: "amy".into(),
            mine: Some(TRole::Owner),
            tenant: vec![("amy".into(), TRole::Owner), ("bob".into(), TRole::Member)],
            namespaces: vec![NsView { name: "docs".into(), role: Some(NRole::Admin), members: vec![("amy".into(), NRole::Admin)] }, NsView { name: "lab".into(), role: None, members: Vec::new() }],
        };
        MemRoles { inner: Arc::new(Mutex::new(RolesInner { view: Some(view), trail: vec!["1 tenant: amy made themselves the first owner".into()], trail_error: None, vault: Vec::new() })), audit: Default::default(), refuse: Default::default(), admin }
    }
    /// The audit trail cannot be read (the fake says why).
    pub fn trail_unreadable(&self, why: &str) {
        let mut g = lock(&self.inner);
        g.trail.clear();
        g.trail_error = Some(why.into());
    }
    /// There is no audit trail yet.
    pub fn clear_trail(&self) {
        lock(&self.inner).trail.clear();
    }
    /// No roles file yet.
    pub fn empty(admin: bool) -> MemRoles {
        let m = MemRoles::new(admin);
        lock(&m.inner).view = None;
        m
    }
    /// An account that is no member of the tenant.
    pub fn stranger(admin: bool) -> MemRoles {
        let m = MemRoles::new(admin);
        if let Some(v) = lock(&m.inner).view.as_mut() {
            v.mine = None;
            v.tenant.clear();
        }
        m
    }
    /// A plain member: sees only the namespaces it is in.
    pub fn member(admin: bool) -> MemRoles {
        let m = MemRoles::new(admin);
        if let Some(v) = lock(&m.inner).view.as_mut() {
            v.mine = Some(TRole::Member);
        }
        m
    }
    pub fn view(&self) -> Option<RolesView> {
        lock(&self.inner).view.clone()
    }
    pub fn vault_saved(&self) -> Vec<String> {
        lock(&self.inner).vault.clone()
    }
}

mem_area!(MemRoles);

impl CloudRolesPort for MemRoles {
    fn load(&self) -> Result<Option<RolesView>, String> {
        refused(&self.refuse)?;
        Ok(lock(&self.inner).view.clone())
    }
    fn make_owner(&self) -> Result<(String, String), String> {
        let mut g = lock(&self.inner);
        if g.view.is_some() {
            return Err("The roles exist already.".into());
        }
        g.view = Some(RolesView { me: "amy".into(), mine: Some(TRole::Owner), tenant: vec![("amy".into(), TRole::Owner)], namespaces: Vec::new() });
        let said = "tenant: amy made themselves the first owner of this machine's tenant".to_string();
        g.trail.push(said.clone());
        Ok(("amy".into(), said))
    }
    fn apply(&self, op: RolesOp) -> Result<Applied, RolesErr> {
        let mut g = lock(&self.inner);
        let Some(v) = g.view.as_mut() else { return Err(RolesErr::Failed("This machine has no roles yet.".into())) };
        if v.mine.is_none_or(|r| r < TRole::Admin) && !matches!(op, RolesOp::AddNsMember { .. }) {
            return Err(RolesErr::Refused("only an owner or an administrator may do that".into()));
        }
        let change = match op {
            RolesOp::AddTenant(n, r) => {
                if v.tenant.iter().any(|(m, _)| *m == n) {
                    return Err(RolesErr::Refused(format!("{n} is already in the tenant")));
                }
                v.tenant.push((n.clone(), r));
                format!("tenant: {n} added as {}", r.word())
            }
            RolesOp::RemoveTenant(n) => {
                v.tenant.retain(|(m, _)| *m != n);
                format!("tenant: {n} removed")
            }
            RolesOp::AddNamespace(n) => {
                v.namespaces.push(NsView { name: n.clone(), role: Some(NRole::Admin), members: vec![(v.me.clone(), NRole::Admin)] });
                format!("namespace {n} created")
            }
            RolesOp::DeleteNamespace(n) => {
                v.namespaces.retain(|s| s.name != n);
                format!("namespace {n} deleted")
            }
            RolesOp::AddNsMember { ns, name, role } => {
                if !v.tenant.iter().any(|(m, _)| *m == name) && name != v.me {
                    return Err(RolesErr::Refused(format!("{name} is not in the tenant")));
                }
                let me = v.me.clone();
                if let Some(s) = v.namespaces.iter_mut().find(|s| s.name == ns) {
                    if name == me {
                        s.role = Some(role);
                    }
                    s.members.push((name.clone(), role));
                }
                format!("namespace {ns}: {name} added as {}", role.word())
            }
            RolesOp::RemoveNsMember { ns, name } => {
                if let Some(s) = v.namespaces.iter_mut().find(|s| s.name == ns) {
                    s.members.retain(|(m, _)| *m != name);
                }
                format!("namespace {ns}: {name} removed")
            }
        };
        g.trail.push(change.clone());
        Ok(Applied { change, trail_error: None })
    }
    fn trail(&self) -> Vec<String> {
        lock(&self.inner).trail.clone()
    }
    fn trail_unreadable(&self) -> Option<String> {
        lock(&self.inner).trail_error.clone()
    }
    fn vault_line(&self) -> String {
        "The shared vault is kept by the built-in cryptography (not externally reviewed).".into()
    }
    fn vault_check(&self, text: &str) -> Result<String, String> {
        let w: Vec<&str> = text.split_whitespace().collect();
        if w.iter().any(|t| t.len() > 300 || t.contains("-----BEGIN") || t.starts_with("hvs.") || t.starts_with("s.")) {
            return Err("a value looks like a token. Never type a token here: give the NAME of the vault secret that holds it.".into());
        }
        match w.as_slice() {
            ["builtin"] => Ok("Change the shared vault to builtin? Secrets already stored are not moved to the other system.".into()),
            ["external", _, _, _, ..] => Ok("Change the shared vault to external? Secrets already stored are not moved to the other system.".into()),
            _ => Err("Type builtin, or: external ADDRESS PATH TOKEN-SECRET-NAME [MOUNT] [NAMESPACE].".into()),
        }
    }
    fn vault_save(&self, text: &str) -> Result<Done, String> {
        refused(&self.refuse)?;
        let word = text.split_whitespace().next().unwrap_or("").to_string();
        lock(&self.inner).vault.push(word.clone());
        Ok(Done { said: format!("The shared vault is kept by {word}. Secrets already stored are not moved to the other system."), action: "settings.shared_vault_provider".into(), detail: word })
    }
}

// ---- Notifications ------------------------------------------------------------------------------------------------------------------------

/// How much of a source's notes the person wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Counted in the bell by kind.
    Show,
    /// Kept in the inbox only: no number, no dot, no sound.
    Quiet,
    /// Not kept at all.
    Off,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Show => "show",
            Level::Quiet => "quiet",
            Level::Off => "off",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Level::Show => "Show",
            Level::Quiet => "Quiet (panel only)",
            Level::Off => "Off",
        }
    }
    pub fn next(self) -> Level {
        match self {
            Level::Show => Level::Quiet,
            Level::Quiet => Level::Off,
            Level::Off => Level::Show,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotifRow {
    pub source: String,
    pub label: String,
    pub level: Level,
}

pub trait NotifsPort: AreaPort {
    fn rows(&self) -> Vec<NotifRow>;
    fn set_level(&self, source: &str, level: Level) -> Result<(), String>;
    /// Camera alerts are described by the chat model.
    fn camvision(&self) -> bool;
    fn set_camvision(&self, on: bool) -> Result<(), String>;
    /// One line: where the person can be reached now (the Matrix account).
    fn reach_line(&self) -> String;
}

#[derive(Clone)]
pub struct MemNotifs {
    rows: Arc<Mutex<Vec<NotifRow>>>,
    cam: Arc<Mutex<bool>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

impl MemNotifs {
    pub fn new(admin: bool) -> MemNotifs {
        let r = |s: &str, l: &str| NotifRow { source: s.into(), label: l.into(), level: Level::Show };
        MemNotifs { rows: Arc::new(Mutex::new(vec![r("scan", "New devices on the network"), r("runs", "Finished assistant runs and jobs"), r("flows", "Flows")])), cam: Arc::new(Mutex::new(false)), audit: Default::default(), refuse: Default::default(), admin }
    }
    pub fn level(&self, source: &str) -> Level {
        lock(&self.rows).iter().find(|r| r.source == source).map_or(Level::Show, |r| r.level)
    }
    pub fn cam(&self) -> bool {
        *lock(&self.cam)
    }
}

mem_area!(MemNotifs);

impl NotifsPort for MemNotifs {
    fn rows(&self) -> Vec<NotifRow> {
        lock(&self.rows).clone()
    }
    fn set_level(&self, source: &str, level: Level) -> Result<(), String> {
        refused(&self.refuse)?;
        // a source that is not listed is refused in words, as the real port does (found by the conformance harness: the fake took it and did nothing)
        match lock(&self.rows).iter_mut().find(|r| r.source == source) {
            Some(r) => {
                r.level = level;
                Ok(())
            }
            None => Err(format!("`{source}` is not a source of notes.")),
        }
    }
    fn camvision(&self) -> bool {
        *lock(&self.cam)
    }
    fn set_camvision(&self, on: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        *lock(&self.cam) = on;
        Ok(())
    }
    fn reach_line(&self) -> String {
        "Where to reach me: nothing set up. Open the Matrix account page to connect one.".into()
    }
}

// ---- Matrix account -----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixAccount {
    pub id: String,
    pub label: String,
    pub user_id: String,
    pub homeserver: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixRoom {
    pub name: String,
    /// New messages are copied into the INBOX.
    pub mirror: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MatrixFacts {
    pub account: Option<MatrixAccount>,
    pub rooms: Vec<MatrixRoom>,
    /// The copy into the INBOX is on for the account.
    pub mirror_on: bool,
    /// Unread copies by room.
    pub unread: Vec<(String, usize)>,
}

/// How the person signs in to the homeserver.
#[derive(Debug)]
pub enum MatrixAuth {
    /// The password is used once to get an access token and is not kept.
    Password { user: String, password: Secret },
    /// An access token; it goes into the person's vault.
    Token(Secret),
}

pub trait MatrixPort: AreaPort {
    fn facts(&self) -> MatrixFacts;
    /// Check the address and the person's network policy, then sign in in the background (the account is kept when it worked). The reason when it is refused.
    fn add(&self, label: &str, homeserver: &str, auth: MatrixAuth, room: &str) -> Result<(), String>;
    /// Send a test message in the background.
    fn test_send(&self) -> Result<(), String>;
    /// The words of the job that runs now.
    fn busy(&self) -> Option<String>;
    /// The answer of the job that ended, once: (it worked, the sentence).
    fn poll(&self) -> Option<(bool, String)>;
    fn set_mirror(&self, on: bool) -> Result<(), String>;
    fn set_room_mirror(&self, room: &str, on: bool) -> Result<MatrixRoom, String>;
    /// Remove the account and its token from the vault; its label.
    fn remove(&self) -> Result<String, String>;
}

struct MatrixInner {
    account: Option<MatrixAccount>,
    rooms: Vec<MatrixRoom>,
    mirror: bool,
    unread: Vec<(String, usize)>,
    running: Option<String>,
    answer: Option<(bool, String)>,
    calls: Vec<String>,
}

#[derive(Clone)]
pub struct MemMatrix {
    inner: Arc<Mutex<MatrixInner>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    /// Hosts the person's network policy does not allow.
    pub blocked: Arc<Mutex<Vec<String>>>,
    admin: bool,
}

impl MemMatrix {
    pub fn new(admin: bool) -> MemMatrix {
        MemMatrix { inner: Arc::new(Mutex::new(MatrixInner { account: None, rooms: Vec::new(), mirror: false, unread: Vec::new(), running: None, answer: None, calls: Vec::new() })), audit: Default::default(), refuse: Default::default(), blocked: Default::default(), admin }
    }
    pub fn with_account(admin: bool) -> MemMatrix {
        let m = MemMatrix::new(admin);
        {
            let mut g = lock(&m.inner);
            g.account = Some(MatrixAccount { id: "m1".into(), label: "Home".into(), user_id: "@alice:fake.test".into(), homeserver: "https://fake.test".into() });
            g.rooms = vec![MatrixRoom { name: "main".into(), mirror: true }, MatrixRoom { name: "alerts".into(), mirror: true }];
        }
        m
    }
    pub fn calls(&self) -> Vec<String> {
        lock(&self.inner).calls.clone()
    }
    pub fn rooms(&self) -> Vec<MatrixRoom> {
        lock(&self.inner).rooms.clone()
    }
    pub fn has_account(&self) -> bool {
        lock(&self.inner).account.is_some()
    }
    /// The job that runs ends with this answer (the fake keeps it running until this is called).
    pub fn finish(&self, ok: bool, text: &str) {
        let mut g = lock(&self.inner);
        if g.running.take().is_some() {
            g.answer = Some((ok, text.into()));
        }
    }
}

mem_area!(MemMatrix);

impl MatrixPort for MemMatrix {
    fn facts(&self) -> MatrixFacts {
        let g = lock(&self.inner);
        MatrixFacts { account: g.account.clone(), rooms: g.rooms.clone(), mirror_on: g.mirror, unread: g.unread.clone() }
    }
    fn add(&self, label: &str, homeserver: &str, auth: MatrixAuth, room: &str) -> Result<(), String> {
        if homeserver.trim().is_empty() {
            return Err("Enter the address of the homeserver.".into());
        }
        let host = homeserver.trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or("").to_string();
        if lock(&self.blocked).contains(&host) {
            return Err(format!("Your account may not reach {host} (the network policy of this account)."));
        }
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        if g.running.is_some() {
            return Err("A Matrix job is still running.".into());
        }
        let who = match &auth {
            MatrixAuth::Password { user, .. } => user.clone(),
            MatrixAuth::Token(_) => "token".to_string(),
        };
        g.calls.push(format!("add {label} {homeserver} {who} {room}"));
        g.account = Some(MatrixAccount { id: "m1".into(), label: label.into(), user_id: format!("@{who}:fake.test"), homeserver: homeserver.into() });
        if !room.is_empty() {
            g.rooms.push(MatrixRoom { name: room.into(), mirror: true });
        }
        g.running = Some("Signing in to the Matrix server".into());
        Ok(())
    }
    fn test_send(&self) -> Result<(), String> {
        let mut g = lock(&self.inner);
        if g.running.is_some() {
            return Err("A Matrix job is still running.".into());
        }
        if g.account.is_none() {
            return Err("Connect a Matrix account first.".into());
        }
        g.calls.push("test_send".into());
        g.running = Some("Sending a test message".into());
        Ok(())
    }
    fn busy(&self) -> Option<String> {
        lock(&self.inner).running.clone()
    }
    fn poll(&self) -> Option<(bool, String)> {
        lock(&self.inner).answer.take()
    }
    fn set_mirror(&self, on: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.inner).mirror = on;
        Ok(())
    }
    fn set_room_mirror(&self, room: &str, on: bool) -> Result<MatrixRoom, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        let r = g.rooms.iter_mut().find(|r| r.name == room).ok_or("no such room")?;
        r.mirror = on;
        Ok(r.clone())
    }
    fn remove(&self) -> Result<String, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        let a = g.account.take().ok_or("There is no Matrix account to remove.")?;
        g.calls.push("remove".into());
        Ok(a.label)
    }
}

// ---- Announce this device -----------------------------------------------------------------------------------------------------------------

pub trait AnnouncePort: AreaPort {
    /// The device answers to its random name on the local network.
    fn on(&self) -> bool;
    /// The name in use, for example `iyakki-1a2b3c.local`.
    fn name(&self) -> String;
    fn set(&self, on: bool) -> Result<(), String>;
}

#[derive(Clone)]
pub struct MemAnnounce {
    on: Arc<Mutex<bool>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

impl MemAnnounce {
    pub fn new(admin: bool) -> MemAnnounce {
        MemAnnounce { on: Arc::new(Mutex::new(true)), audit: Default::default(), refuse: Default::default(), admin }
    }
    pub fn is_on(&self) -> bool {
        *lock(&self.on)
    }
}

mem_area!(MemAnnounce);

impl AnnouncePort for MemAnnounce {
    fn on(&self) -> bool {
        *lock(&self.on)
    }
    fn name(&self) -> String {
        "iyakki-1a2b3c.local".into()
    }
    fn set(&self, on: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        *lock(&self.on) = on;
        Ok(())
    }
}
