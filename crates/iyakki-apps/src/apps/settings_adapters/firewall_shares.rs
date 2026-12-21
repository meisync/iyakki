//! The real ports of the `firewall-shares` Settings area (Firewall, Shared folders): the area crate's traits over the firewall engine and its block
//! log (`iyakki-fw`) and over the shared-folder manager and the media server, through the same objects the classic pages use. The panel writes the
//! audit line of what the person did; the adapter writes none of its own.
//!
//! The per-rule packet counts come from the engine by the note each rule is counted under, mapped to the rule id of the page (`counts_by_rule`, F-SDK-460).

use std::sync::Arc;

use iyakki_app_settings_firewall_shares::ports::{self as p, Applied, Blocked, CastAnswer, CastJob, ForwardLine, FwConfig, FwOutgoing, FwRule, FwStatus, FwView, OutLists, OutRuleLine, Ping, PortForwardLine, Preset, Proto, RuleKind, ShareAccess, ShareDraft, ShareInfo, ShareMode, Uploads};
use iyakki_fw::blocked::BlockLog;
use iyakki_fw::engine::Status;
use iyakki_fw::model::{self as m, Config};
use iyakki_fw::service::Handle;
use iyakki_shared::sharedfolder as sf;

use super::Env;

/// The two real ports of the area, for this person, over the process-wide firewall engine.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::FirewallSettingsPort>, Box<dyn p::SharesPort>) {
    (Box::new(RealFirewall::new(env, Handle::Global, iyakki_fw::service::block_log())), Box::new(RealShares::new(env, Handle::Global)))
}

// ---- Firewall -------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealFirewall {
    env: Env,
    handle: Handle,
    log: Arc<BlockLog>,
    /// False in a window on someone else's computer: the page shows, and changes nothing.
    pub(crate) writable: bool,
}

fn preset_to(x: Preset) -> m::Preset {
    match x {
        Preset::Ssh => m::Preset::Ssh,
        Preset::RemoteDesktop => m::Preset::RemoteDesktop,
        Preset::SharedFolders => m::Preset::SharedFolders,
        Preset::K3sApi => m::Preset::K3sApi,
        Preset::NodePorts => m::Preset::NodePorts,
        Preset::StoreNodePort => m::Preset::StoreNodePort,
        Preset::DnsService => m::Preset::DnsService,
        Preset::WebServer => m::Preset::WebServer,
        Preset::MediaServer => m::Preset::MediaServer,
    }
}

fn preset_from(x: m::Preset) -> Preset {
    match x {
        m::Preset::Ssh => Preset::Ssh,
        m::Preset::RemoteDesktop => Preset::RemoteDesktop,
        m::Preset::SharedFolders => Preset::SharedFolders,
        m::Preset::K3sApi => Preset::K3sApi,
        m::Preset::NodePorts => Preset::NodePorts,
        m::Preset::StoreNodePort => Preset::StoreNodePort,
        m::Preset::DnsService => Preset::DnsService,
        m::Preset::WebServer => Preset::WebServer,
        m::Preset::MediaServer => Preset::MediaServer,
    }
}

fn kind_to(x: RuleKind) -> m::Kind {
    match x {
        RuleKind::Host => m::Kind::Host,
        RuleKind::Ip => m::Kind::Ip,
        RuleKind::Range => m::Kind::Range,
        RuleKind::Cidr => m::Kind::Cidr,
    }
}

fn kind_from(x: m::Kind) -> RuleKind {
    match x {
        m::Kind::Host => RuleKind::Host,
        m::Kind::Ip => RuleKind::Ip,
        m::Kind::Range => RuleKind::Range,
        m::Kind::Cidr => RuleKind::Cidr,
    }
}

fn proto_to(x: Proto) -> m::Proto {
    match x {
        Proto::Both => m::Proto::Both,
        Proto::Tcp => m::Proto::Tcp,
        Proto::Udp => m::Proto::Udp,
    }
}

fn proto_from(x: m::Proto) -> Proto {
    match x {
        m::Proto::Both => Proto::Both,
        m::Proto::Tcp => Proto::Tcp,
        m::Proto::Udp => Proto::Udp,
    }
}

fn ping_to(x: Ping) -> m::Ping {
    match x {
        Ping::Off => m::Ping::Off,
        Ping::Local => m::Ping::Local,
        Ping::Anyone => m::Ping::Anyone,
    }
}

fn ping_from(x: m::Ping) -> Ping {
    match x {
        m::Ping::Off => Ping::Off,
        m::Ping::Local => Ping::Local,
        m::Ping::Anyone => Ping::Anyone,
    }
}

fn rule_to(r: &FwRule) -> m::Rule {
    m::Rule { id: r.id, enabled: r.enabled, kind: kind_to(r.kind), value: r.value.clone(), proto: proto_to(r.proto), ports: r.ports.clone(), iface: r.iface.clone(), comment: r.comment.clone(), expires: r.expires }
}

fn out_to(o: &FwOutgoing) -> iyakki_fw::outbound::OutConfig {
    use iyakki_fw::outbound as ob;
    ob::OutConfig {
        enabled: o.enabled,
        block_by_default: o.block_by_default,
        rules: o.lists.rules.iter().map(|r| ob::OutRule { id: r.id, enabled: r.enabled, verdict: if r.allow { ob::Verdict::Allow } else { ob::Verdict::Block }, dest: r.dest.clone(), proto: proto_to(r.proto), ports: r.ports.clone(), iface: r.iface.clone(), note: r.note.clone() }).collect(),
        forwards: o.lists.forwards.iter().map(|f| ob::ForwardRule { id: f.id, enabled: f.enabled, from_iface: f.from_iface.clone(), to_iface: f.to_iface.clone(), dest: f.dest.clone(), proto: proto_to(f.proto), ports: f.ports.clone(), note: f.note.clone() }).collect(),
        port_forwards: o.lists.port_forwards.iter().map(|p| ob::PortForward { id: p.id, enabled: p.enabled, iface: p.iface.clone(), proto: proto_to(p.proto), port: p.port, to: p.to.clone(), to_port: p.to_port, note: p.note.clone() }).collect(),
    }
}

fn out_from(o: &iyakki_fw::outbound::OutConfig) -> FwOutgoing {
    use iyakki_fw::outbound as ob;
    let lists = OutLists {
        rules: o.rules.iter().map(|r| OutRuleLine { id: r.id, enabled: r.enabled, allow: r.verdict == ob::Verdict::Allow, dest: r.dest.clone(), proto: proto_from(r.proto), ports: r.ports.clone(), iface: r.iface.clone(), note: r.note.clone() }).collect(),
        forwards: o.forwards.iter().map(|f| ForwardLine { id: f.id, enabled: f.enabled, from_iface: f.from_iface.clone(), to_iface: f.to_iface.clone(), dest: f.dest.clone(), proto: proto_from(f.proto), ports: f.ports.clone(), note: f.note.clone() }).collect(),
        port_forwards: o.port_forwards.iter().map(|p| PortForwardLine { id: p.id, enabled: p.enabled, iface: p.iface.clone(), proto: proto_from(p.proto), port: p.port, to: p.to.clone(), to_port: p.to_port, note: p.note.clone() }).collect(),
    };
    let mut out = FwOutgoing { enabled: o.enabled, block_by_default: o.block_by_default, lists, ..FwOutgoing::default() };
    out.recount();
    out
}

fn rule_from(r: &m::Rule) -> FwRule {
    FwRule { id: r.id, kind: kind_from(r.kind), value: r.value.clone(), proto: proto_from(r.proto), ports: r.ports.clone(), iface: r.iface.clone(), comment: r.comment.clone(), enabled: r.enabled, expires: r.expires }
}

fn config_from(c: &Config) -> FwConfig {
    FwConfig {
        enabled: c.enabled,
        presets: c.presets.iter().map(|x| preset_from(*x)).collect(),
        rules: c.rules.iter().map(rule_from).collect(),
        ping: ping_from(c.ping),
        trust_containers: c.trust_containers,
        vpn_local: c.vpn_local,
        refresh_minutes: c.refresh_minutes,
        outgoing: out_from(&c.outgoing),
    }
}

/// The engine's configuration with the person's edits on top: what the page can edit comes from `d`, what it cannot (the counter of ids) stays as it is
/// in `base`.
fn config_to(d: &FwConfig, base: &Config) -> Config {
    let mut c = base.clone();
    c.enabled = d.enabled;
    c.presets = d.presets.iter().map(|x| preset_to(*x)).collect();
    c.ping = ping_to(d.ping);
    c.trust_containers = d.trust_containers;
    c.vpn_local = d.vpn_local;
    c.refresh_minutes = d.refresh_minutes;
    c.outgoing = out_to(&d.outgoing);
    c.rules = d.rules.iter().map(rule_to).collect();
    c.next_id = c.rules.iter().map(|r| r.id).max().unwrap_or(0).max(base.next_id.saturating_sub(1)) + 1;
    c
}

fn status_from(s: &Status) -> FwStatus {
    match s {
        Status::On => FwStatus::On,
        Status::Pending { secs_left } => FwStatus::Pending { secs_left: *secs_left },
        Status::Off => FwStatus::Off,
        Status::OffThisBoot => FwStatus::OffThisBoot,
        Status::NotProtected(w) => FwStatus::NotProtected(w.clone()),
        Status::Unavailable(w) => FwStatus::Unavailable(w.clone()),
    }
}

/// The engine counts what each rule let in under the note the rule was built with (`rule 3: office`, a preset's own words); the page asks by rule id. A note
/// that is not a rule of the page (a preset) is left out, two notes of one rule add up, the order is the order first seen. F-SDK-460 (lane U2).
pub(crate) fn counts_by_rule(counts: &[iyakki_fw::ruleset::RuleCount]) -> Vec<(u32, u64)> {
    let mut out: Vec<(u32, u64)> = Vec::new();
    for c in counts {
        let Some(id) = iyakki_fw::ruleset::rule_id_of_note(&c.note) else { continue };
        match out.iter_mut().find(|(i, _)| *i == id) {
            Some((_, n)) => *n = n.saturating_add(c.packets),
            None => out.push((id, c.packets)),
        }
    }
    out
}

impl RealFirewall {
    pub(crate) fn new(env: &Env, handle: Handle, log: Arc<BlockLog>) -> RealFirewall {
        RealFirewall { env: env.clone(), handle, log, writable: !iyakki_shared::hostfiles::enabled() && iyakki_fw::service::engine_is_here() }
    }

    fn guard(&self) -> Result<(), String> {
        self.env.need_admin().map_err(|_| "Only administrators can change the firewall.".to_string())?;
        if !iyakki_fw::service::engine_is_here() {
            return Err(iyakki_fw::service::ELSEWHERE_WHY.into());
        }
        if !self.writable {
            return Err("This window runs on another computer; it cannot change IYAKKI's firewall.".into());
        }
        Ok(())
    }
}

impl p::FirewallSettingsPort for RealFirewall {
    fn is_admin(&self) -> bool {
        self.env.admin
    }
    fn writable(&self) -> bool {
        self.writable
    }
    fn view(&self) -> Result<FwView, String> {
        if !iyakki_fw::service::engine_is_here() {
            // the stand-in engine knows nothing of the core's rules: say so, never "off"
            return Ok(FwView { status: FwStatus::Unavailable(iyakki_fw::service::ELSEWHERE_WHY.into()), last_error: None, ssh_boot: false, warnings: Vec::new() });
        }
        let v = self.handle.lock().view();
        Ok(FwView { status: status_from(&v.status), last_error: v.last_error, ssh_boot: v.ssh_boot, warnings: v.warnings })
    }
    fn config(&self) -> Result<FwConfig, String> {
        Ok(config_from(self.handle.lock().config()))
    }
    fn check_rule(&self, r: &FwRule) -> Result<Vec<String>, String> {
        Ok(iyakki_fw::validate::check_rule(&rule_to(r))?.warnings)
    }
    fn local_networks(&self) -> Vec<String> {
        iyakki_fw::ruleset::local_networks(false)
            .into_iter()
            .map(|a| match a {
                iyakki_fw::ruleset::Addr::Exact(ip) => ip.to_string(),
                iyakki_fw::ruleset::Addr::Range(a, b) => format!("{a}-{b}"),
                iyakki_fw::ruleset::Addr::Cidr(ip, len) => format!("{ip}/{len}"),
            })
            .collect()
    }
    fn apply(&mut self, cfg: FwConfig) -> Result<Applied, String> {
        self.guard()?;
        let user = self.env.user.clone();
        let mut e = self.handle.lock();
        let before = e.config().clone();
        let next = config_to(&cfg, &before);
        let waiting = matches!(e.status(), Status::Pending { .. });
        let opens = !waiting && next.only_opens_from(&before);
        e.propose(next, &user).map_err(|e| format!("Not applied: {e}"))?;
        let kept = opens && matches!(e.status(), Status::Pending { .. }) && e.keep(&user).is_ok();
        Ok(Applied { kept })
    }
    fn keep(&mut self) -> Result<(), String> {
        self.guard()?;
        let user = self.env.user.clone();
        self.handle.lock().keep(&user)
    }
    fn revert(&mut self) -> Result<(), String> {
        self.guard()?;
        let why = format!("{} pressed Revert", self.env.user);
        let user = self.env.user.clone();
        self.handle.lock().revert_by(&user, &why)
    }
    fn disable_now(&mut self) -> Result<(), String> {
        self.guard()?;
        let user = self.env.user.clone();
        self.handle.lock().disable_now(&user).map_err(|e| format!("Could not switch the firewall off: {e}"))
    }
    fn dns_refresh(&mut self) {
        let user = self.env.user.clone();
        if let Err(e) = self.handle.lock().request_dns_refresh_by(&user) {
            self.env.audit("firewall.dns_refresh_failed", &e);
        }
    }
    fn blocked(&self) -> (u64, Vec<Blocked>) {
        let total = self.handle.lock().counters().map_or(0, |c| c.0);
        let now = iyakki_clock::now_unix();
        let list = self
            .log
            .recent()
            .into_iter()
            .map(|b| Blocked {
                ago_secs: (now - b.at).max(0),
                src: b.src.to_string(),
                proto: match b.proto {
                    6 => "tcp".into(),
                    17 => "udp".into(),
                    1 | 58 => "ping".into(),
                    n => n.to_string(),
                },
                dport: b.dport,
                count: b.count,
            })
            .collect();
        (total, list)
    }
    fn clear_blocked(&mut self) {
        // the program's list is the core's: the core clears its own (an administrator's call); a refusal is a line of the audit log
        let user = self.env.user.clone();
        let r = if matches!(self.handle, Handle::Global) { iyakki_fw::service::clear_block_log(&user) } else { Ok(self.log.clear()) };
        if let Err(e) = r {
            self.env.audit("firewall.clear_blocked_failed", &e);
        }
    }
    fn vpn_line(&self) -> Option<String> {
        self.env.net.vpn_manager().guard_line()
    }
    fn rule_counts(&self) -> Vec<(u32, u64)> {
        // empty while the firewall is not in force or the kernel cannot say (the engine says so by an empty list): the page then shows no number
        counts_by_rule(&self.handle.lock().rule_counts())
    }
    fn audit(&mut self, action: &str, detail: &str) {
        self.env.audit(action, detail);
    }
    fn check_outgoing(&self, o: &FwOutgoing) -> Result<(), String> {
        iyakki_fw::outbound::check(&out_to(o))
    }
    fn now(&self) -> i64 {
        iyakki_clock::now_unix()
    }
    fn export_json(&self) -> Result<String, String> {
        Ok(self.handle.lock().config().to_json())
    }
    fn import_json(&self, text: &str) -> Result<FwConfig, String> {
        Config::from_json(text).map(|c| config_from(&c))
    }
    fn copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
    fn clipboard(&self) -> Option<String> {
        crate::ui::clipboard::latest()
    }
}

// ---- Shared folders -------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealShares {
    env: Env,
    /// The firewall engine the "firewall blocks this share" question and the "open it" change go to.
    fw: Handle,
    /// The one call to a player that runs now (each casting button makes one, on a thread of its own).
    cast: super::jobs::Worker<Result<CastAnswer, String>>,
    /// The running developer volume shares as the core last said them, and when (the page asks at every frame; the core is asked every two seconds).
    volumes: Option<(std::time::Instant, Vec<p::VolumeShareView>)>,
}

fn access_from(a: sf::Access) -> ShareAccess {
    match a {
        sf::Access::Token => ShareAccess::Token,
        sf::Access::Password => ShareAccess::Password,
        sf::Access::Open => ShareAccess::Open,
        sf::Access::Local => ShareAccess::Local,
    }
}

fn access_to(a: ShareAccess) -> sf::Access {
    match a {
        ShareAccess::Token => sf::Access::Token,
        ShareAccess::Password => sf::Access::Password,
        ShareAccess::Open => sf::Access::Open,
        ShareAccess::Local => sf::Access::Local,
    }
}

fn uploads_from(c: &sf::ShareCfg) -> Uploads {
    match (c.upload, c.mkdir, c.overwrite) {
        (false, _, _) => Uploads::ReadOnly,
        (true, false, _) => Uploads::Upload,
        (true, true, false) => Uploads::UploadAndFolders,
        (true, true, true) => Uploads::UploadFoldersReplace,
    }
}

fn mode_from(m: sf::Mode) -> ShareMode {
    match m {
        sf::Mode::Files => ShareMode::Files,
        sf::Mode::Website => ShareMode::Website,
    }
}

fn draft_from(d: &sf::Draft) -> ShareDraft {
    ShareDraft {
        name: d.name.clone(),
        folder: d.folder.clone(),
        mode: mode_from(d.mode),
        access: access_from(d.access),
        password: String::new(),
        confirm_open: d.confirm_open,
        uploads: match (d.upload, d.mkdir, d.overwrite) {
            (false, _, _) => Uploads::ReadOnly,
            (true, false, _) => Uploads::Upload,
            (true, true, false) => Uploads::UploadAndFolders,
            (true, true, true) => Uploads::UploadFoldersReplace,
        },
        max_upload_mb: d.max_upload_mb,
        show_hidden: d.show_hidden,
        expiry_secs: d.expiry_secs,
        bind: d.bind.clone(),
        port: d.port,
        keep_running: d.keep_running,
    }
}

fn draft_to(d: &ShareDraft) -> sf::Draft {
    sf::Draft {
        name: d.name.clone(),
        folder: d.folder.clone(),
        mode: if d.mode == ShareMode::Website { sf::Mode::Website } else { sf::Mode::Files },
        access: access_to(d.access),
        upload: d.uploads != Uploads::ReadOnly,
        mkdir: matches!(d.uploads, Uploads::UploadAndFolders | Uploads::UploadFoldersReplace),
        overwrite: d.uploads == Uploads::UploadFoldersReplace,
        show_hidden: d.show_hidden,
        max_upload_mb: d.max_upload_mb,
        bind: d.bind.clone(),
        port: d.port,
        password: d.password.clone(),
        expiry_secs: d.expiry_secs,
        keep_running: d.keep_running,
        confirm_open: d.confirm_open,
    }
}

impl RealShares {
    pub(crate) fn new(env: &Env, fw: Handle) -> RealShares {
        RealShares { env: env.clone(), fw, cast: super::jobs::Worker::default(), volumes: None }
    }
}

impl p::SharesPort for RealShares {
    fn is_admin(&self) -> bool {
        self.env.admin
    }
    fn list(&mut self) -> Result<Vec<ShareInfo>, String> {
        let m = self.env.net.shared_folders();
        m.tick();
        Ok(m
            .list()
            .into_iter()
            .map(|i| ShareInfo {
                uploads: uploads_from(&i.cfg),
                mode: mode_from(i.cfg.mode),
                access: access_from(i.cfg.access),
                id: i.cfg.id,
                name: i.cfg.name,
                folder: i.cfg.folder,
                show_hidden: i.cfg.show_hidden,
                port: i.cfg.port,
                expiry_secs: i.cfg.expiry_secs,
                running: i.running,
                left: i.left,
                clients: i.clients,
                urls: i.urls,
                error: i.error,
            })
            .collect())
    }
    fn draft_of(&self, id: &str) -> Option<ShareDraft> {
        self.env.net.shared_folders().get(id).map(|c| draft_from(&sf::draft_of(&c)))
    }
    fn create(&mut self, d: &ShareDraft) -> Result<String, String> {
        self.env.net.shared_folders().create(&draft_to(d))
    }
    fn update(&mut self, id: &str, d: &ShareDraft) -> Result<(), String> {
        self.env.net.shared_folders().update(id, &draft_to(d))
    }
    fn start(&mut self, id: &str) -> Result<(), String> {
        self.env.net.shared_folders().start(id)
    }
    fn stop(&mut self, id: &str) -> Result<(), String> {
        self.env.net.shared_folders().stop(id);
        Ok(())
    }
    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.env.net.shared_folders().delete(id)
    }
    fn new_token(&mut self, id: &str) -> Result<(), String> {
        self.env.net.shared_folders().new_token(id)
    }
    fn stop_all(&mut self) -> usize {
        let m = self.env.net.shared_folders();
        let running: Vec<String> = m.list().into_iter().filter(|i| i.running).map(|i| i.cfg.id).collect();
        running.iter().for_each(|id| m.stop(id));
        running.len()
    }
    fn media_status(&self) -> Option<(u16, usize)> {
        self.env.net.agent().upnp_serve_status_for(self.env.net.acting_user())
    }
    fn media_followers(&self) -> Vec<(String, String, i64)> {
        self.env.net.agent().helpers_b4().upnp_subscribers(self.env.net.acting_user()).1
    }
    fn media_folders(&self) -> usize {
        self.env.net.agent().helpers_b4().upnp_serve_share_folders(self.env.net.data_root(), self.env.net.acting_user()).len()
    }
    fn media_set(&mut self, on: bool) -> Result<String, String> {
        self.env.need_admin().map_err(|_| "Only administrators change the media server.".to_string())?;
        let user = self.env.net.acting_user().to_string();
        if !on {
            let was = self.env.net.agent().upnp_serve_stop_user(&user);
            return Ok(if was { "The media server is off. Players can no longer see or play your files.".into() } else { "The media server was already off.".into() });
        }
        let log = self.env.net.audit_sink();
        self.env.net.agent().helpers_b4().upnp_start_for(self.env.net.data_root(), &user, log)
    }
    fn firewall_blocks(&self, port: u16) -> bool {
        {
            let e = self.fw.lock();
            e.managed() && !e.would_allow_tcp("192.168.0.2".parse().expect("a fixed address"), port)
        }
    }
    fn open_firewall_for_shares(&mut self) -> Result<bool, String> {
        self.env.need_admin().map_err(|_| "Only administrators change the firewall.".to_string())?;
        if iyakki_shared::hostfiles::enabled() {
            return Err("This window runs on another computer; it cannot change IYAKKI's firewall.".into());
        }
        if !iyakki_fw::service::engine_is_here() {
            return Err(iyakki_fw::service::ELSEWHERE_WHY.into());
        }
        let user = self.env.user.clone();
        let mut e = self.fw.lock();
        let mut c = e.config().clone();
        if c.has(m::Preset::SharedFolders) {
            return Ok(true);
        }
        let before = c.clone();
        c.set_preset(m::Preset::SharedFolders, true);
        let waiting = matches!(e.status(), Status::Pending { .. });
        let opens = !waiting && c.only_opens_from(&before);
        e.propose(c, &user).map_err(|e| format!("Not applied: {e}"))?;
        Ok(opens && matches!(e.status(), Status::Pending { .. }) && e.keep(&user).is_ok())
    }
    fn home_folder(&self) -> String {
        self.env.net.home_root().to_string_lossy().to_string()
    }
    fn lan_addresses(&self) -> Vec<String> {
        crate::agent().host_probe().lan_addresses()
    }
    fn audit(&mut self, action: &str, detail: &str) {
        self.env.audit(action, detail);
    }
    fn qr_of(&self, id: &str) -> Option<p::Qr> {
        let url = self.env.net.shared_folders().list().into_iter().find(|i| i.cfg.id == id).and_then(|i| i.urls.into_iter().next())?;
        iyakki_qr::qr::encode(url.as_bytes()).map(|q| p::Qr { size: q.size, bits: (0..q.size).flat_map(|y| (0..q.size).map(move |x| (x, y))).map(|(x, y)| q.get(x, y)).collect() })
    }
    fn cast_items(&self) -> Vec<(String, String, bool)> {
        self.env.net.agent().helpers_b4().cast_items(self.env.net.acting_user())
    }
    fn cast_start(&mut self, job: CastJob) -> Result<(), String> {
        let agent = self.env.net.agent().clone();
        let user = self.env.net.acting_user().to_string();
        self.cast.start("Talking to the player", move || {
            let b = agent.helpers_b4();
            match job {
                CastJob::Find => b.cast_find().map(CastAnswer::Found),
                CastJob::Play { player, item } => b.cast_play(&user, &player, &item).map(CastAnswer::Said),
                CastJob::Pause { player } => b.cast_move(&player, "pause", 0).map(CastAnswer::Said),
                CastJob::Resume { player } => b.cast_move(&player, "resume", 0).map(CastAnswer::Said),
                CastJob::Jump { player, secs } => b.cast_move(&player, "by", secs).map(CastAnswer::Said),
                CastJob::Progress { player } => b.cast_progress(&player).map(|(t, at)| CastAnswer::Progress(t, at)),
                CastJob::Stop { player } => b.cast_stop(&player).map(CastAnswer::Said),
            }
        })
    }
    fn cast_poll(&mut self) -> Option<Result<CastAnswer, String>> {
        self.cast.take().map(|r| r.and_then(|x| x))
    }
    fn volume_share(&mut self, req: &p::VolumeShareRequest) -> Result<String, String> {
        self.env.need_admin().map_err(|_| "Only administrators can share a developer volume.".to_string())?;
        // the core checks the namespace is a developer namespace of this computer, the claim, that no pod writes to it, and logs the start
        let info = self.env.svc.b3().kube_share_start(&self.env.policy, self.env.net.acting_user(), &req.namespace, &req.claim, &req.folder, &req.name, req.this_machine_only, req.hours)?;
        self.volumes = None;
        Ok(format!("{} is shared read only ({}).", info.name, info.access))
    }
    fn volume_shares(&mut self) -> Vec<p::VolumeShareView> {
        if !self.env.admin {
            return Vec::new();
        }
        if let Some((at, v)) = &self.volumes {
            if at.elapsed() < std::time::Duration::from_secs(2) {
                return v.clone();
            }
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let list: Vec<p::VolumeShareView> = self
            .env
            .svc
            .b3()
            .kube_share_list()
            .into_iter()
            .map(|i| p::VolumeShareView { id: i.id, name: i.name, namespace: i.namespace, claim: i.claim, folder: i.folder, access: i.access, left_secs: if i.until == 0 { 0 } else { (i.until - now).max(1) } })
            .collect();
        self.volumes = Some((std::time::Instant::now(), list.clone()));
        list
    }
    fn volume_share_stop(&mut self, id: &str) -> Result<(), String> {
        self.env.need_admin().map_err(|_| "Only administrators can stop a developer volume share.".to_string())?;
        let r = self.env.svc.b3().kube_share_stop(&self.env.policy, self.env.net.acting_user(), id);
        self.volumes = None;
        r
    }
    fn package_drop(&mut self) -> Result<p::PackageDrop, String> {
        self.env.need_admin().map_err(|_| "Only administrators can change this.".to_string())?;
        let m = self.env.net.shared_folders();
        let folder = self.env.net.data_root().join("local").join("packages");
        std::fs::create_dir_all(&folder).map_err(|e| format!("Could not make the packages folder: {e}"))?;
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o750));
        }
        let password = crate::agent().host_probe().random_hex(6);
        let id = m.create_package_drop(&folder, &password)?;
        m.start(&id)?;
        let info = m.list().into_iter().find(|i| i.cfg.id == id);
        let (url, port) = info.map(|i| (i.urls.first().cloned().unwrap_or_default(), i.cfg.port)).unwrap_or_default();
        let how = format!("curl -T ffmpeg-libs-....tar.gz -u iyakki:{password} {}", url.trim_end_matches('/'));
        crate::ui::clipboard::copy(&how);
        Ok(p::PackageDrop { how, port })
    }
}
