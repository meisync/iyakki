//! The real ports of the `people` Settings area (Cloud mode, Cloud access, Notifications, Matrix account, Announce this device): the area crate's traits over the
//! same old port objects and functions the classic pages used (the cloud-mode setting, the roles lists of the tenant and their audit trail, the person's inbox
//! levels, the Matrix connector, the device-name switch of the network port). The panel writes the audit line of what the person did; the adapter writes none
//! of its own. A Matrix sign-in and a test message run on one named thread of a [`Worker`] and are polled.
//!
//! A Matrix password or token travels only as a [`Secret`](p::Secret): the adapter passes it to the connector once (`expose()` is read there and nowhere
//! else) and never formats it, logs it or stores it.

use std::collections::BTreeMap;

use iyakki_agent_api::MatrixAuth as ApiAuth;
use iyakki_app_settings_people::ports::{self as p, Applied, CloudFacts, Done, Level, MatrixAccount, MatrixAuth, MatrixFacts, MatrixRoom, NRole, NotifRow, NsView, RolesErr, RolesOp, RolesView, TRole};
use iyakki_shared::cloudroles::{self as cr, Change, NsRole, Roles, TenantRole};
use iyakki_shared::inbox::Level as InboxLevel;

use super::jobs::Worker;
use super::Env;

/// The real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::CloudPort>, Box<dyn p::CloudRolesPort>, Box<dyn p::NotifsPort>, Box<dyn p::MatrixPort>, Box<dyn p::AnnouncePort>) {
    (Box::new(RealCloud { env: env.clone() }), Box::new(RealRoles { env: env.clone() }), Box::new(RealNotifs { env: env.clone() }), Box::new(RealMatrix::new(env)), Box::new(RealAnnounce { env: env.clone() }))
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

// ---- Cloud mode ---------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealCloud {
    pub(super) env: Env,
}

area_port!(RealCloud);

impl p::CloudPort for RealCloud {
    fn facts(&self) -> CloudFacts {
        let setting = self.env.sys.cloud_setting();
        // what the shell decided: the same decision from the same facts (the machine's setting, the command line and the hardware)
        let c = iyakki_shared::cloudmode::detect(setting);
        CloudFacts {
            setting: setting.label().into(),
            window_why: iyakki_cloudmode::window_mode().then(|| iyakki_cloudmode::WINDOW_WHY.to_string()),
            on: c.on,
            why: c.why.clone(),
            hidden_apps: c.hidden_apps.iter().map(|a| a.label().to_string()).collect(),
            hidden_pages: c.hidden_settings_pages.iter().map(|s| s.to_string()).collect(),
            hidden_rows: c.hidden_device_rows.iter().map(|s| s.to_string()).collect(),
            fn_keys_off: c.fn_keys_off,
            ai_summary: self.env.sys.ai_machine_summary(),
            show_all_ai: self.env.sys.show_all_ai(),
        }
    }
    fn next_setting(&self) -> Result<String, String> {
        let next = self.env.sys.cloud_setting().next();
        self.env.sys.set_cloud_setting(next)?;
        Ok(next.label().into())
    }
    fn set_show_all_ai(&self, on: bool) -> Result<(), String> {
        self.env.sys.set_show_all_ai(on)
    }
}

// ---- Cloud access (roles) -----------------------------------------------------------------------------------------------------------------

pub(crate) struct RealRoles {
    pub(super) env: Env,
}

area_port!(RealRoles);

fn trole(r: TenantRole) -> TRole {
    match r {
        TenantRole::Member => TRole::Member,
        TenantRole::Admin => TRole::Admin,
        TenantRole::Owner => TRole::Owner,
    }
}

fn nrole(r: NsRole) -> NRole {
    match r {
        NsRole::Viewer => NRole::Viewer,
        NsRole::Editor => NRole::Editor,
        NsRole::Admin => NRole::Admin,
    }
}

fn from_trole(r: TRole) -> TenantRole {
    match r {
        TRole::Member => TenantRole::Member,
        TRole::Admin => TenantRole::Admin,
        TRole::Owner => TenantRole::Owner,
    }
}

fn from_nrole(r: NRole) -> NsRole {
    match r {
        NRole::Viewer => NsRole::Viewer,
        NRole::Editor => NsRole::Editor,
        NRole::Admin => NsRole::Admin,
    }
}

/// The typed shared-vault setting, as a checked `Setting`. A value that looks like a token is refused without being echoed.
fn vault_setting_from(text: &str) -> Result<iyakki_shared::sharedvault::Setting, String> {
    use iyakki_shared::sharedvault::{ExternalRef, Provider, Setting, FILE_VERSION};
    let w: Vec<&str> = text.split_whitespace().collect();
    if w.iter().any(|t| t.len() > 300 || t.contains("-----BEGIN") || t.starts_with("hvs.") || t.starts_with("s.")) {
        return Err("a value looks like a token. Never type a token here: give the NAME of the vault secret that holds it.".into());
    }
    let s = match w.as_slice() {
        ["builtin"] => Setting { v: FILE_VERSION, provider: Provider::Builtin, external: None },
        ["external", address, path, token_secret, rest @ ..] if rest.len() <= 2 => Setting {
            v: FILE_VERSION,
            provider: Provider::External,
            external: Some(ExternalRef { address: address.to_string(), mount: rest.first().map(|m| m.to_string()).unwrap_or_else(|| "secret".into()), path: path.to_string(), namespace: rest.get(1).map(|n| n.to_string()), token_secret: token_secret.to_string() }),
        },
        _ => return Err("Type builtin, or: external ADDRESS PATH TOKEN-SECRET-NAME [MOUNT] [NAMESPACE].".into()),
    };
    s.check()?;
    Ok(s)
}

impl RealRoles {
    fn file(&self) -> std::path::PathBuf {
        cr::path(&self.env.dir)
    }

    fn now() -> u64 {
        iyakki_clock::now_unix().max(0) as u64
    }
}

impl p::CloudRolesPort for RealRoles {
    fn load(&self) -> Result<Option<RolesView>, String> {
        let Some(r) = cr::load(&self.file())? else { return Ok(None) };
        let me = self.env.user.clone();
        let namespaces = r
            .visible_namespaces(&me)
            .into_iter()
            .map(|(name, role)| {
                let members = if role.is_some() { r.namespaces.get(&name).map(|m| m.iter().map(|(n, x)| (n.clone(), nrole(*x))).collect()).unwrap_or_default() } else { Vec::new() };
                NsView { name, role: role.map(nrole), members }
            })
            .collect();
        Ok(Some(RolesView { mine: r.tenant_role(&me).map(trole), tenant: r.tenant.iter().map(|(n, x)| (n.clone(), trole(*x))).collect(), namespaces, me }))
    }
    fn make_owner(&self) -> Result<(String, String), String> {
        let me = self.env.user.clone();
        if cr::load(&self.file())?.is_some() {
            return Err("The roles exist already; the owner cannot be made again.".into());
        }
        // the first owner of this machine's tenant: once, while there is no file
        let r = Roles::new(&me)?;
        let c = Change(format!("tenant: {me} made themselves the first owner of this machine's tenant"));
        cr::save(&self.file(), &r)?;
        let _ = cr::append_audit(&cr::audit_path(&self.env.dir), Self::now(), &c);
        Ok((me, c.0))
    }
    fn apply(&self, op: RolesOp) -> Result<Applied, RolesErr> {
        let me = self.env.user.clone();
        let mut r = match cr::load(&self.file()) {
            Ok(Some(r)) => r,
            Ok(None) => return Err(RolesErr::Failed("This machine has no roles yet: choose Make me the owner first.".into())),
            Err(e) => return Err(RolesErr::Failed(e)),
        };
        let done = match op {
            RolesOp::AddTenant(n, role) => r.add_tenant_member(&me, &n, from_trole(role)),
            RolesOp::RemoveTenant(n) => r.remove_tenant_member(&me, &n),
            RolesOp::AddNamespace(n) => r.create_namespace(&me, &n),
            RolesOp::DeleteNamespace(n) => r.delete_namespace(&me, &n),
            RolesOp::AddNsMember { ns, name, role } => r.add_namespace_member(&me, &ns, &name, from_nrole(role)),
            RolesOp::RemoveNsMember { ns, name } => r.remove_namespace_member(&me, &ns, &name),
        };
        let c = done.map_err(RolesErr::Refused)?;
        cr::save(&self.file(), &r).map_err(RolesErr::Failed)?;
        let trail_error = cr::append_audit(&cr::audit_path(&self.env.dir), Self::now(), &c).err();
        Ok(Applied { change: c.0, trail_error })
    }
    fn trail(&self) -> Vec<String> {
        // a missing file is no trail yet; one that cannot be read is said by `trail_unreadable` (F-SDK-7498)
        std::fs::read_to_string(cr::audit_path(&self.env.dir)).unwrap_or_default().lines().map(|l| l.to_string()).collect()
    }
    fn trail_unreadable(&self) -> Option<String> {
        match std::fs::read_to_string(cr::audit_path(&self.env.dir)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Some(e.to_string()),
            _ => None,
        }
    }
    fn vault_line(&self) -> String {
        crate::agent().sharedvault_page_line(&self.env.dir)
    }
    fn vault_check(&self, text: &str) -> Result<String, String> {
        let s = vault_setting_from(text)?;
        Ok(format!("Change the shared vault to {}? Secrets already stored are not moved to the other system, and the built-in cryptography is not externally reviewed. Nothing secret is typed here: an external vault is reached with the NAME of a vault secret that holds its token.", s.provider.word()))
    }
    fn vault_save(&self, text: &str) -> Result<Done, String> {
        let s = vault_setting_from(text)?;
        s.save(&self.env.dir, &self.env.user)?;
        Ok(Done { said: format!("{} Secrets already stored are not moved to the other system.", s.summary()), action: "settings.shared_vault_provider".into(), detail: s.provider.word().into() })
    }
}

// ---- Notifications ------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealNotifs {
    pub(super) env: Env,
}

area_port!(RealNotifs);

fn level(l: InboxLevel) -> Level {
    match l {
        InboxLevel::Show => Level::Show,
        InboxLevel::Quiet => Level::Quiet,
        InboxLevel::Off => Level::Off,
    }
}

fn to_inbox(l: Level) -> InboxLevel {
    match l {
        Level::Show => InboxLevel::Show,
        Level::Quiet => InboxLevel::Quiet,
        Level::Off => InboxLevel::Off,
    }
}

fn account_of(a: &iyakki_agent_api::MatrixAccount) -> MatrixAccount {
    MatrixAccount { id: a.id.clone(), label: a.label.clone(), user_id: a.user_id.clone(), homeserver: a.homeserver.clone() }
}

fn room_of(r: &iyakki_agent_api::MatrixRoom) -> MatrixRoom {
    MatrixRoom { name: r.name.clone(), mirror: r.mirror }
}

impl p::NotifsPort for RealNotifs {
    fn rows(&self) -> Vec<NotifRow> {
        let levels: BTreeMap<String, InboxLevel> = self.env.sys.notif_levels();
        self.env.sys.notif_sources().into_iter().map(|(source, label)| NotifRow { level: levels.get(&source).copied().map_or(Level::Show, level), source, label }).collect()
    }
    fn set_level(&self, source: &str, l: Level) -> Result<(), String> {
        // a level for a name that is not one of the listed sources would be kept for ever and do nothing: refuse it in words (found by the conformance harness)
        if !self.env.sys.notif_sources().iter().any(|(s, _)| s == source) {
            return Err(format!("`{source}` is not a source of notes."));
        }
        self.env.sys.notif_set_level(source, to_inbox(l))
    }
    fn camvision(&self) -> bool {
        self.env.sys.camvision_on()
    }
    fn set_camvision(&self, on: bool) -> Result<(), String> {
        self.env.sys.camvision_set(on)
    }
    fn reach_line(&self) -> String {
        let ms = self.env.sys.matrix();
        match ms.accounts().first() {
            None => "Where to reach me: nothing set up. Press a to connect a Matrix account (your own server or any homeserver).".into(),
            Some(a) => {
                let rooms: Vec<MatrixRoom> = ms.rooms(&a.id).iter().map(room_of).collect();
                let on = ms.mirror_on(&a.id);
                let unread = if on { ms.unread_by_room(&a.id) } else { Vec::new() };
                let room = iyakki_app_settings_people::matrix::rooms_words(&rooms, &unread);
                let copy = if on { "New messages of your saved rooms are copied into the INBOX (m turns that off)." } else { "m copies new messages of your saved rooms into the INBOX (off now)." };
                format!("Where to reach me: Matrix \"{}\" ({}), {room}. t sends a test message, x removes it. {copy} Flows send through the Notify step (Also tell me by: matrix).", a.label, a.user_id)
            }
        }
    }
}

// ---- Matrix account -----------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealMatrix {
    pub(super) env: Env,
    job: Worker<(bool, String)>,
}

area_port!(RealMatrix);

impl RealMatrix {
    pub(crate) fn new(env: &Env) -> RealMatrix {
        RealMatrix { env: env.clone(), job: Worker::default() }
    }

    fn first(&self) -> Option<iyakki_agent_api::MatrixAccount> {
        self.env.sys.matrix().accounts().into_iter().next()
    }

    /// The refusal of the person's network policy for this server, if there is one.
    fn policy(&self, homeserver: &str) -> Result<(), String> {
        let host = self.env.sys.host_of(homeserver);
        if !homeserver.starts_with("cluster") && !self.env.sys.allows_host(&host) {
            return Err(format!("Your account may not reach {host} (the network policy of this account)."));
        }
        Ok(())
    }
}

impl p::MatrixPort for RealMatrix {
    fn facts(&self) -> MatrixFacts {
        let ms = self.env.sys.matrix();
        let Some(a) = ms.accounts().into_iter().next() else { return MatrixFacts::default() };
        let mirror_on = ms.mirror_on(&a.id);
        let unread = if mirror_on { ms.unread_by_room(&a.id) } else { Vec::new() };
        MatrixFacts { rooms: ms.rooms(&a.id).iter().map(room_of).collect(), account: Some(account_of(&a)), mirror_on, unread }
    }
    fn add(&self, label: &str, homeserver: &str, auth: MatrixAuth, room: &str) -> Result<(), String> {
        let hs = self.env.sys.matrix_check_homeserver(homeserver)?;
        self.policy(&hs)?;
        let auth = match auth {
            MatrixAuth::Password { user, password } => ApiAuth::Password { user, password: password.expose().to_string() },
            MatrixAuth::Token(t) => ApiAuth::Token(t.expose().to_string()),
        };
        let (ms, label, room) = (self.env.sys.matrix(), label.to_string(), room.to_string());
        self.job.start("Signing in to the Matrix server", move || match ms.add(&label, &hs, auth, &room) {
            Ok(a) => {
                let tail = if ms.rooms(&a.id).is_empty() { " No room is set yet: add the room id (a again) before flows can message you.".to_string() } else { String::new() };
                (true, format!("Signed in as {} and kept the access token in your vault.{tail} Press t to send a test message.", a.user_id))
            }
            Err(e) => (false, e),
        })
    }
    fn test_send(&self) -> Result<(), String> {
        let Some(a) = self.first() else { return Err("Connect a Matrix account first (press a).".into()) };
        self.policy(&a.homeserver)?;
        let ms = self.env.sys.matrix();
        self.job.start("Sending a test message", move || match ms.test_send(&a.id) {
            Ok(note) => (true, format!("Test message {} ({}).", note, a.label)),
            Err(e) => (false, e),
        })
    }
    fn busy(&self) -> Option<String> {
        self.job.busy()
    }
    fn poll(&self) -> Option<(bool, String)> {
        self.job.take().map(|r| r.unwrap_or_else(|e| (false, e)))
    }
    fn set_mirror(&self, on: bool) -> Result<(), String> {
        let a = self.first().ok_or("Connect a Matrix account first (press a).")?;
        self.env.sys.matrix().set_mirror(&a.id, on)
    }
    fn set_room_mirror(&self, room: &str, on: bool) -> Result<MatrixRoom, String> {
        let a = self.first().ok_or("Connect a Matrix account first (press a).")?;
        self.env.sys.matrix().set_room_mirror(&a.id, room, on).map(|r| room_of(&r))
    }
    fn remove(&self) -> Result<String, String> {
        let a = self.first().ok_or("There is no Matrix account to remove.")?;
        self.env.sys.matrix().remove(&a.id)?;
        Ok(a.label)
    }
}

// ---- Announce this device -----------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAnnounce {
    pub(super) env: Env,
}

area_port!(RealAnnounce);

impl p::AnnouncePort for RealAnnounce {
    fn on(&self) -> bool {
        self.env.net.announce_on()
    }
    fn name(&self) -> String {
        let root = self.env.net.data_root();
        let st = iyakki_shared::devname::read_status(&root);
        if self.env.net.announce_on() && st.on && !st.host.is_empty() { st.host } else { format!("{}.local", iyakki_shared::devname::label(&root)) }
    }
    fn set(&self, on: bool) -> Result<(), String> {
        self.env.net.set_announce(Some(on))
    }
}
