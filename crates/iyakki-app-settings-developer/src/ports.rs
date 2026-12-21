//! The ports of the `developer` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Developer mode, Git and
//! SSH keys and USB-C pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real implementation of each
//! trait is the shell adapter's (over the developer-mode service, the git key store and the direct-link engine of the agent), written by the merge owner.
//!
//! The ports carry plain values: every sentence the old page composed from engine types (`stamp`, `ago`, `scope_text`) is made by the real port and
//! arrives here as text, so the panels need no engine type. Every call that changes something returns the sentence to show, or the reason it was
//! refused (the real port enforces the policy; the panel also refuses a person who is not an administrator before it asks).

use std::sync::{Arc, Mutex};

/// What every page of the area asks: who the person is, the audit log, the clipboard.
pub trait AreaPort {
    /// The person is an administrator (the Developer and USB-C pages change nothing for anyone else).
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
    /// Put text on the clipboard.
    fn copy(&self, text: &str);
}

// ---- Developer mode ---------------------------------------------------------------------------------------------------------------------

/// One scope a paired computer can hold (`Scope::ALL` of the engine).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeInfo {
    pub id: String,
    pub describe: String,
    pub dangerous: bool,
}

/// The pairing code on the screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PairingInfo {
    pub code: String,
    /// The certificate fingerprint, as it is typed against what the other computer prints.
    pub fingerprint: String,
    /// "On the computer: iyakki dev pair <address> ... (m:ss left)".
    pub instructions: String,
    /// The scope ids the computer that pairs will get.
    pub scopes: Vec<String>,
    /// The OS DEV box is on for this code: the computer that pairs holds full trust at once and gets ssh (D-OSDEV-NO-CARDS-1211).
    pub os_dev: bool,
    /// How long the full trust of an OS DEV pairing lasts: `session`, `4h` or `forever` (D-OSDEV-TRUST-FOREVER-1211).
    pub lifetime: String,
}

/// The three lifetimes of an OS DEV pairing, as the ids the core takes.
pub const LIFETIMES: [&str; 3] = ["session", "4h", "forever"];

/// The words of a lifetime on the Pair panel.
pub fn lifetime_words(l: &str) -> &'static str {
    match l {
        "session" => "until developer mode is off or I sign out",
        "4h" => "4 hours",
        "none" => "not at all: every approval still asks",
        _ => "forever (until I revoke it)",
    }
}

/// The label of the Trusted dev computer box under OS DEV (D-DEVPAIR-TRUST-1212).
/// What the Developer page, the summary and the status say on a dev image (the same words as the core's).
pub const DEV_IMAGE_NOTE: &str = "this image trusts newly paired computers by default";

/// The row of the dev-image switch for secret-class actions (never drawn on a release image).
pub const SECRET_CLASS_LABEL: &str = "Dev image: no cards for secret-class actions";

pub const TRUSTED_BOX_LABEL: &str = "Trusted dev computer (answers every approval itself; test machines only)";

/// The line under the OS DEV box, shown BEFORE the pairing completes (the apps crate has a test that it equals the shared one).
pub fn os_dev_pair_note() -> String {
    format!("OS DEV: this computer will never ask for approval, because it becomes a Trusted dev computer (the box below, ticked by default; untick it to keep approvals). {FULL_TRUST_WARNING} On pairing, ssh will be opened for this computer's key only (key login, no password, no root) while developer mode is on. Forever survives sign-out and restart (an exception to the last words above), and developer mode's automatic switch-off does not end it; only revoking the pairing or switching full trust off does.")
}

/// A computer asking to run commands here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellRequest {
    /// `shell`, `power`, `patch`, or a developer-namespace card: `kube.create`, `kube.reveal`, `kube.delete`, `kube.share` (F-K8S-35).
    pub kind: String,
    pub computer: String,
    pub account: String,
    pub as_root: bool,
    pub why: String,
}

/// "May restart without asking" held for a computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestartGrant {
    /// Kept until the person switches it off (developer mode stays on with it).
    pub persist: bool,
    pub text: String,
}

/// "Patches without asking" (`patches`) or "Trusted dev computer" held for a computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trust {
    pub patches: bool,
    /// "App development trusted" (neither patches nor full trust).
    pub app: bool,
    pub text: String,
}

/// A paired computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Computer {
    pub name: String,
    /// "key ... acts as ... paired ... last used ... scopes: ..."
    pub detail: String,
    /// The ids of the scopes it holds.
    pub scopes: Vec<String>,
    /// The web service scopes (`api:flows`, `api:flows:read`).
    pub api: Vec<String>,
    /// The core contract scopes.
    pub core: Vec<String>,
    /// What removing it takes away (the sentence under "Remove this computer").
    pub removal_text: String,
    /// It holds the power scope, so the restart box applies.
    pub may_restart: bool,
    pub restart: Option<RestartGrant>,
    pub trust: Option<Trust>,
}

/// Everything the Developer page draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DevSnapshot {
    pub on: bool,
    /// "on, switches off at ..." when on.
    pub status_text: String,
    pub port: u16,
    pub pairing: Option<PairingInfo>,
    /// "the firewall blocks the developer port ... Allow", when it does.
    pub fw_hint: Option<String>,
    /// "the local network may reach the developer port until ..." while a one-time rule stands.
    pub fw_pair_text: Option<String>,
    pub network_wide: bool,
    /// One line per computer approved to run commands without asking.
    pub auto_shell: Vec<String>,
    pub pending: Vec<ShellRequest>,
    pub sessions: Vec<String>,
    /// (it worked, the line), newest first.
    pub activity: Vec<(bool, String)>,
    pub computers: Vec<Computer>,
    pub scopes: Vec<ScopeInfo>,
    /// (family, what it covers): the families of the web service an administrator can grant.
    pub api_families: Vec<(String, String)>,
    pub core_scopes: Vec<String>,
    pub wasm_tiles: bool,
    pub core_contract: bool,
    pub relay: bool,
    pub relay_summary: String,
    pub relay_pin: String,
    pub ui_socket: bool,
    pub resume: bool,
    /// A developer/test image (`IMAGE_PROFILE=dev`): OS DEV is the default preset and a new pairing is trusted (F-DEV-34). Release images: false.
    pub dev_image: bool,
    /// The dev-image switch "no cards for secret-class actions" (F-DEV-35); always false on a release image.
    pub secret_class: bool,
}

/// How far a "trusted" switch reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustLevel {
    Patches,
    /// "App development trusted": the cards of app development only.
    App,
    /// "Trusted dev computer" (full trust): every card a person could answer, but never the never-list.
    Everything,
}

/// The words of the full-trust warning card (the same words as the shared trusted-computer module; the apps crate has a test that they match).
pub const FULL_TRUST_TITLE: &str = "Turn on full trust?";
pub const FULL_TRUST_WARNING: &str = "This lets a connected computer answer every question this computer would ask you, so it can change settings, install and remove software and act on your files without you being asked. Use full trust only on a dedicated development or test machine. Do not turn it on for a computer that holds valuable, sensitive or personal data (your own accounts, vault secrets, private files, other people's data). Every answer is written to the audit log. You can switch it off at any time. If you chose Keep until I switch it off, it stays on after sign-out and restart until you switch it off; a switch with a time ends at that time and at sign-out.";
pub const FULL_TRUST_ON: &str = "Turn on full trust";
pub const FULL_TRUST_OFF: &str = "Keep it off";
pub const FULL_TRUST_LINE: &str = "full trust: dedicated machine only, no valuable, sensitive or personal data";
pub const APP_TRUST_LINE: &str = "lets a connected computer manage the apps it installs";

/// A change the Developer page asks the port to make. Each one is what a key or a button of the old page did, through `DevModeApi` or the core handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevAction {
    Enable { hours: u32 },
    Disable,
    Extend { hours: u32 },
    StartPairing,
    CancelPairing,
    AllowPairingThroughFirewall,
    AllowPeer(String),
    NetworkWide(bool),
    SetPairingScope { scope: String, on: bool },
    /// Show a pairing code whose computer will get exactly these scopes (D-DEVMODE-UX-1: chosen before pairing; the port makes the same checked calls as StartPairing and SetPairingScope).
    StartPairingWith { scopes: Vec<String> },
    /// Set the scopes of the open pairing to exactly these.
    SetPairingScopes { scopes: Vec<String> },
    /// The OS DEV box of the open code: full trust at once and ssh for the computer that pairs (D-OSDEV-NO-CARDS-1211).
    SetPairingOsDev { on: bool },
    /// The lifetime of the OS DEV full trust of the open code: `session`, `4h` or `forever` (D-OSDEV-TRUST-FOREVER-1211).
    SetPairingLifetime { lifetime: String },
    SetScope { computer: String, scope: String, on: bool },
    GrantDiagnostic(String),
    SetApiScope { computer: String, scope: String, on: bool },
    SetCoreScope { computer: String, scope: String, on: bool },
    ShellApprove { computer: String, minutes: u32 },
    ShellApproveAndAuto { computer: String },
    ShellDeny(String),
    ShellAutoOff,
    Disconnect(String),
    RestartGrant { computer: String, on: bool },
    RestartKeep { computer: String, on: bool },
    Trust { computer: String, level: TrustLevel, hours: Option<u32> },
    TrustOff(String),
    RemovePairing(String),
    SetWasmTiles(bool),
    /// The dev-image switch "no cards for secret-class actions" (F-DEV-35): a person's tap on the device.
    SetSecretClass(bool),
    SetCoreContract(bool),
    SetRelay(bool),
    SetRelayPin(String),
    SetUiSocket(bool),
    SetResume(bool),
}

/// The facts of the short summary on top of the Developer page (F-SDK-7503), read from the core. Each one is None when the core did
/// not serve it: the page then says "cannot read this from the core" with a Retry, never "none" (the rule of F-SDK-7498). The paired
/// computers are not here: they come with the snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DevGlance {
    /// The update state in one sentence ("IYAKKI 0.2.0 is installed; restart to use it").
    pub update: Option<String>,
    /// The version kept before this one: `Some(Some(v))` v is kept, `Some(None)` the core says none is kept, `None` not served.
    pub previous: Option<Option<String>>,
    /// When the computer last started and how the session before it ended ("today at 07:40, ended cleanly").
    pub last_restart: Option<String>,
}

/// What the Developer page asks.
pub trait DeveloperPort: AreaPort {
    fn snapshot(&self) -> DevSnapshot;
    /// Make one change; the sentence to show, or the reason it was refused.
    fn apply(&self, a: &DevAction) -> Result<String, String>;
    /// The facts of the summary on top (F-SDK-7503). The default serves none of them, so a port that does not know them makes the
    /// page say it cannot read them, never "none".
    fn glance(&self) -> DevGlance {
        DevGlance::default()
    }
}

// ---- Git and SSH keys -------------------------------------------------------------------------------------------------------------------

/// A QR code: `size` modules a side, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qr {
    pub size: usize,
    pub bits: Vec<bool>,
}

/// One row of the Git page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitRow {
    /// A connection to a git host.
    Conn { id: String, name: String, detail: String, tested: Option<bool>, default: bool, notes: Vec<String> },
    /// An SSH key in the vault.
    Key { id: String, fingerprint: String, public: String, short: String, passphrase: bool, remembered: bool, used_by: Vec<String> },
    /// A host rule (which key or token a host uses).
    Host { host: String, what: String, has_key: bool, has_token: bool },
    /// A host whose key was trusted.
    Known { host: String, port: u16, kind: String, fingerprint: String },
}

impl GitRow {
    /// The name the row is listed and heard by.
    pub fn label(&self) -> String {
        match self {
            GitRow::Conn { name, .. } => format!("connection  {name}"),
            GitRow::Key { id, .. } => format!("key  {id}"),
            GitRow::Host { host, .. } => format!("host {host}"),
            GitRow::Known { host, port, .. } => format!("trusted  {}", if *port == 22 { host.clone() } else { format!("{host}:{port}") }),
        }
    }
}

/// The form "Connect Git or Gitea" (add) or the same on one connection (edit, `id` set).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnSpec {
    pub id: Option<String>,
    pub name: String,
    /// 0 GitHub, 1 GitLab, 2 Gitea or Forgejo, 3 another git server.
    pub kind: usize,
    pub url: String,
    pub account: String,
    /// 0 token, 1 SSH key.
    pub method: usize,
    pub token: String,
    pub key: String,
    /// D-FABLE-10 (F-SDK-7804): the person's yes to one certificate of one host and port, given at the wizard's test step (`None`: the system's trust).
    pub pin: Option<Pin>,
}

/// The certificate a server showed, as the person compares it (D-FABLE-10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertView {
    pub host: String,
    pub port: u16,
    /// `SHA256:` and the hex, in pairs.
    pub fingerprint: String,
}

/// D-FABLE-10: a pin is the person's yes to ONE certificate fingerprint for ONE host and port. It is given on a hard-ask card in one place only (the test step of
/// the connection wizard), kept with the connection, and never replaced by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
}

/// The host and port an address names (https 443, http 80 when none is written).
pub fn host_and_port(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let auth = auth.rsplit('@').next().unwrap_or(auth);
    let default = match scheme.to_ascii_lowercase().as_str() {
        "https" => 443,
        "http" => 80,
        _ => return None,
    };
    let (host, port) = match auth.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || h.starts_with('[') => (h.trim_matches(['[', ']']).to_ascii_lowercase(), p.parse::<u16>().ok()?),
        _ => (auth.to_ascii_lowercase(), default),
    };
    (!host.is_empty()).then_some((host, port))
}

/// The one rule of a pin, used by every port before a request or a save: the pin is for this very host and port, and the certificate the server shows now is the
/// one that was trusted. A changed certificate is refused with both fingerprints; nothing is replaced.
pub fn check_pin(url: &str, pin: &Pin, shown: &CertView) -> Result<(), String> {
    let Some((host, port)) = host_and_port(url) else { return Err("The address is not an http or https address, so there is no certificate to trust.".into()) };
    if (host.as_str(), port) != (pin.host.as_str(), pin.port) {
        return Err(format!("The certificate you trusted was for {}:{}; this address is {host}:{port}. Look at its certificate and trust it again on the test step.", pin.host, pin.port));
    }
    if (shown.host.as_str(), shown.port) != (pin.host.as_str(), pin.port) || shown.fingerprint != pin.fingerprint {
        return Err(format!("The certificate of {host}:{port} changed. You trusted {}; the server now shows {}. Nothing was replaced. If you know why, look at the new certificate on the test step and trust it on purpose.", pin.fingerprint, shown.fingerprint));
    }
    Ok(())
}

/// F-SDK-7804: a Gitea instance of this computer's cluster (from Platform services): what the wizard lists. The token of it is in the vault and never here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterInstance {
    pub instance: String,
    pub title: String,
    pub url: String,
    /// Why it cannot be used from here yet (empty: it can).
    pub problem: String,
}

/// What the Git page asks: the person's keys, connections and known hosts (the engine keeps keys in the vault and audits the changes itself).
pub trait GitKeysPort: AreaPort {
    /// The QR code of `text` (a key's public half; F-SDK-391), or `None` when the port cannot make one. The page only asks with the public text,
    /// never the private half. The default makes none.
    fn qr_of(&self, _text: &str) -> Option<Qr> {
        None
    }
    fn rows(&self) -> Vec<GitRow>;
    fn key_ids(&self) -> Vec<String>;
    fn generate(&self, name: &str, comment: &str) -> Result<String, String>;
    /// `key` is the pasted text or a path of a file the person's account may read.
    fn import(&self, name: &str, key: &str, passphrase: &str, remember: bool) -> Result<String, String>;
    fn unlock(&self, id: &str, passphrase: &str, remember: bool) -> Result<String, String>;
    fn delete_key(&self, id: &str) -> Result<String, String>;
    /// An empty `key` removes the rule.
    fn set_host_key(&self, host: &str, key: &str) -> Result<String, String>;
    fn set_token(&self, host: &str, user: &str, token: &str) -> Result<String, String>;
    fn remove_host_rule(&self, host: &str) -> Result<String, String>;
    fn forget_known(&self, host: &str, port: u16) -> Result<String, String>;
    /// F-SDK-7804: the Gitea instances of this computer's cluster, for the wizard's list. The default lists none (the wizard then sends the person to Platform services).
    fn cluster_instances(&self) -> Vec<ClusterInstance> {
        Vec::new()
    }
    /// F-SDK-7804: connect the cluster's Gitea `instance` under `name`, with the token its record keeps in the vault (nothing is typed). Nothing is stored on a refusal.
    fn save_cluster_connection(&self, _instance: &str, _name: &str) -> Result<String, String> {
        Err("This page cannot connect the Gitea of this computer's cluster yet: use Platform services.".into())
    }
    fn set_default(&self, id: &str) -> Result<String, String>;
    fn remove_connection(&self, id: &str) -> Result<String, String>;
    fn save_connection(&self, spec: &ConnSpec) -> Result<String, String>;
    /// F-SDK-7804 (fifth step): the name and email the commits of this computer carry. The default says in words that this page cannot set them yet (the
    /// wizard shows it on its step and stores nothing); a port that can, says so by overriding it. Where the identity is kept is the core's decision.
    fn set_commit_identity(&self, _name: &str, _email: &str) -> Result<String, String> {
        Err("This page cannot set the name and email of commits yet: leave both empty, or set them in the git settings of this computer.".into())
    }
    /// Start the test of a connection (the real port runs it on a worker); `poll_test` gives the answer later.
    fn start_test(&self, id: &str) -> Result<String, String>;
    /// F-SDK-7804: the same test of a connection that is not saved yet (the wizard's fourth step): the host's own API asked with the token the person typed, nothing
    /// stored; `poll_test` gives the answer later under an empty id. The default says in words that it cannot be done, and the wizard goes on to the save.
    fn start_test_spec(&self, _spec: &ConnSpec) -> Result<String, String> {
        Err("This connection cannot be tried before it is saved: save it, then press Test.".into())
    }
    fn poll_test(&self) -> Option<(String, Result<String, String>)>;
    /// D-FABLE-10: the certificate the server of `url` shows now, for the person to compare (the wizard's test step). Looking asks nothing of the person and trusts
    /// nothing. The default says in words that this page cannot.
    fn peer_certificate(&self, _url: &str) -> Result<CertView, String> {
        Err("This page cannot show the certificate of a server yet.".into())
    }
}

// ---- USB-C direct link ------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Pass,
    Fail,
    Wait,
}

/// What a step that has something to do offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbAction {
    Authorize,
    Pair,
    Speed,
    Watch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbCheck {
    pub title: String,
    pub text: String,
    pub state: CheckState,
    pub action: Option<UsbAction>,
}

/// The result of one look at the cable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsbReport {
    pub last: String,
    pub checks: Vec<UsbCheck>,
    /// "name . addresses . speed . other computer: ..." or `None` when there is no interface yet.
    pub link: Option<String>,
    pub speed_note: String,
}

impl UsbReport {
    pub fn all_green(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|c| c.state == CheckState::Pass)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UsbConfig {
    /// Fixed private addresses 10.77.0.1 and 10.77.0.2 on the cable.
    pub fixed_pair: bool,
    /// Let in more than developer mode, the peer beacon and ping.
    pub allow_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsbJob {
    Check,
    Authorize,
    /// The code shown on the other computer.
    Pair(String),
    Speed,
    Watch,
}

/// What the USB-C page asks. The slow jobs run on the real port's worker; `running` and `note` say how far they are.
pub trait UsbcPort: AreaPort {
    fn report(&self) -> Option<UsbReport>;
    fn config(&self) -> UsbConfig;
    fn save_config(&self, c: &UsbConfig) -> Result<(), String>;
    /// Start a job; nothing starts while another runs.
    fn start(&self, job: &UsbJob);
    /// What the worker is doing, in words.
    fn running(&self) -> Option<String>;
    /// The answer of the last button: (it worked, words).
    fn note(&self) -> Option<(bool, String)>;
    /// The diagnostic text (no keys, no pairing codes).
    fn diagnostic(&self) -> Option<String>;
}

// ---- in-memory fakes --------------------------------------------------------------------------------------------------------------------

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the three fakes share: the person, the audit lines and the clipboard.
#[derive(Default)]
struct Common {
    admin: bool,
    audit: Vec<(String, String)>,
    copied: Vec<String>,
}

/// An in-memory developer mode: it keeps the state of a [`DevSnapshot`], does the simple changes to it and records every call.
#[derive(Clone)]
pub struct MemDeveloper {
    common: Arc<Mutex<Common>>,
    snap: Arc<Mutex<DevSnapshot>>,
    calls: Arc<Mutex<Vec<DevAction>>>,
    refuse: Arc<Mutex<Option<String>>>,
    /// The summary facts the page reads (F-SDK-7503); all served by default.
    glance: Arc<Mutex<DevGlance>>,
}

impl MemDeveloper {
    /// An administrator and a machine with developer mode off and nothing paired.
    pub fn new() -> MemDeveloper {
        let snap = DevSnapshot {
            port: 7700,
            scopes: [("debug", "look at the screen and logs", false), ("files", "read and write files", false), ("shell", "run commands", true), ("power", "restart or switch off", true)]
                .into_iter()
                .map(|(id, d, x)| ScopeInfo { id: id.into(), describe: d.into(), dangerous: x })
                .collect(),
            api_families: vec![("api:flows".into(), "flows".into()), ("api:files".into(), "files".into())],
            core_scopes: vec!["settings:read".into(), "chat".into()],
            ..DevSnapshot::default()
        };
        // made-up summary facts, all served (a test sets `DevGlance::default()` for a core that serves none)
        let glance = DevGlance { update: Some("IYAKKI 0.1.0 runs; nothing waits for a restart.".into()), previous: Some(Some("0.0.9".into())), last_restart: Some("today at 07:40, ended cleanly".into()) };
        MemDeveloper { common: Arc::new(Mutex::new(Common { admin: true, ..Common::default() })), snap: Arc::new(Mutex::new(snap)), calls: Arc::default(), refuse: Arc::default(), glance: Arc::new(Mutex::new(glance)) }
    }

    /// Change the summary facts the page reads (F-SDK-7503).
    pub fn set_glance(&self, g: DevGlance) {
        *lock(&self.glance) = g;
    }

    pub fn set_admin(&self, on: bool) {
        lock(&self.common).admin = on;
    }

    /// Change the state the page reads.
    pub fn edit(&self, f: impl FnOnce(&mut DevSnapshot)) {
        f(&mut lock(&self.snap));
    }

    /// Pair a computer (holding these scopes) without going through a page.
    pub fn pair(&self, name: &str, scopes: &[&str]) {
        lock(&self.snap).computers.push(Computer {
            name: name.into(),
            detail: format!("key ab12 . acts as admin . paired today . scopes: {}", scopes.join(", ")),
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
            removal_text: format!("{name} must be paired again to connect."),
            may_restart: scopes.contains(&"power"),
            ..Computer::default()
        });
    }

    /// Refuse every change with this reason (`None`: accept).
    pub fn refuse_with(&self, why: Option<&str>) {
        *lock(&self.refuse) = why.map(str::to_string);
    }

    pub fn calls(&self) -> Vec<DevAction> {
        lock(&self.calls).clone()
    }

    pub fn audit_lines(&self) -> Vec<(String, String)> {
        lock(&self.common).audit.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        lock(&self.common).copied.clone()
    }

    pub fn state(&self) -> DevSnapshot {
        lock(&self.snap).clone()
    }
}

impl Default for MemDeveloper {
    fn default() -> Self {
        MemDeveloper::new()
    }
}

impl AreaPort for MemDeveloper {
    fn is_admin(&self) -> bool {
        lock(&self.common).admin
    }
    fn audit(&self, action: &str, detail: &str) {
        lock(&self.common).audit.push((action.into(), detail.into()));
    }
    fn copy(&self, text: &str) {
        lock(&self.common).copied.push(text.into());
    }
}

fn toggle(list: &mut Vec<String>, id: &str, on: bool) {
    list.retain(|x| x != id);
    if on {
        list.push(id.to_string());
    }
}

impl DeveloperPort for MemDeveloper {
    fn snapshot(&self) -> DevSnapshot {
        self.state()
    }

    fn glance(&self) -> DevGlance {
        lock(&self.glance).clone()
    }

    fn apply(&self, a: &DevAction) -> Result<String, String> {
        lock(&self.calls).push(a.clone());
        if let Some(why) = lock(&self.refuse).clone() {
            return Err(why);
        }
        let mut s = lock(&self.snap);
        let say = |m: &str| Ok(m.to_string());
        match a {
            DevAction::Enable { hours } => {
                s.on = true;
                s.status_text = format!("on (port {}), switches off after {hours} h", s.port);
                say("Developer mode is on.")
            }
            DevAction::Disable => {
                s.on = false;
                s.pairing = None;
                for c in &mut s.computers {
                    c.restart = None;
                    c.trust = None;
                }
                say("Developer mode is off.")
            }
            DevAction::Extend { hours } => say(&format!("Developer mode now switches off {hours} h later.")),
            DevAction::StartPairing => {
                s.pairing = Some(PairingInfo { code: "123456".into(), fingerprint: "AB:CD:EF:01:23:45".into(), instructions: "On the computer: iyakki dev pair 192.168.1.5:7700".into(), scopes: vec!["debug".into()], os_dev: false, lifetime: "forever".into() });
                say("Type the code on the computer.")
            }
            DevAction::StartPairingWith { scopes } => {
                s.pairing = Some(PairingInfo { code: "123456".into(), fingerprint: "AB:CD:EF:01:23:45".into(), instructions: "On the computer: iyakki dev pair 192.168.1.5:7700".into(), scopes: scopes.clone(), os_dev: false, lifetime: "forever".into() });
                say("Type the code on the computer.")
            }
            DevAction::SetPairingScopes { scopes } => match s.pairing.as_mut() {
                Some(p) => {
                    p.scopes = scopes.clone();
                    say("The computer that pairs will get the scopes shown.")
                }
                None => Err("No pairing code is showing.".into()),
            },
            DevAction::SetPairingOsDev { on } => match s.pairing.as_mut() {
                Some(p) => {
                    p.os_dev = *on;
                    say(if *on { "The computer that pairs will never ask for approval and ssh will be opened for it." } else { "The computer that pairs will ask for approvals." })
                }
                None => Err("No pairing code is showing.".into()),
            },
            DevAction::SetPairingLifetime { lifetime } => match s.pairing.as_mut() {
                Some(p) if LIFETIMES.contains(&lifetime.as_str()) || lifetime == "none" => {
                    p.lifetime = lifetime.clone();
                    say("The lifetime of the full trust is set.")
                }
                Some(_) => Err("The lifetime is session, 4h or forever.".into()),
                None => Err("No pairing code is showing.".into()),
            },
            DevAction::CancelPairing => {
                s.pairing = None;
                say("The pairing code is cancelled.")
            }
            DevAction::AllowPairingThroughFirewall => say("The firewall lets the local network reach the developer port."),
            DevAction::AllowPeer(p) => say(&format!("The firewall lets {p} reach the developer port.")),
            DevAction::NetworkWide(on) => {
                s.network_wide = *on;
                say("The firewall rule changed.")
            }
            DevAction::SetPairingScope { scope, on } => match s.pairing.as_mut() {
                Some(p) => {
                    toggle(&mut p.scopes, scope, *on);
                    say("The computer that pairs will get the scopes shown.")
                }
                None => Err("No pairing code is showing.".into()),
            },
            DevAction::SetScope { computer, scope, on } => match s.computers.iter_mut().find(|c| &c.name == computer) {
                Some(c) => {
                    toggle(&mut c.scopes, scope, *on);
                    c.may_restart = c.scopes.iter().any(|x| x == "power");
                    say(&format!("{computer} now holds: {}.", c.scopes.join(", ")))
                }
                None => Err("No such computer.".into()),
            },
            DevAction::GrantDiagnostic(name) => match s.computers.iter_mut().find(|c| &c.name == name) {
                Some(c) => {
                    for sc in ["debug", "files", "shell"] {
                        toggle(&mut c.scopes, sc, true);
                    }
                    say(&format!("{name} may now help diagnose."))
                }
                None => Err("No such computer.".into()),
            },
            DevAction::SetApiScope { computer, scope, on } => match s.computers.iter_mut().find(|c| &c.name == computer) {
                Some(c) => {
                    toggle(&mut c.api, scope, *on);
                    say(&format!("{computer} may call in the web service: {}.", c.api.join(", ")))
                }
                None => Err("No such computer.".into()),
            },
            DevAction::SetCoreScope { computer, scope, on } => match s.computers.iter_mut().find(|c| &c.name == computer) {
                Some(c) => {
                    toggle(&mut c.core, scope, *on);
                    say(&format!("{computer} may use in the core contract: {}.", c.core.join(", ")))
                }
                None => Err("No such computer.".into()),
            },
            DevAction::ShellApprove { computer, minutes } => {
                s.pending.retain(|r| &r.computer != computer);
                say(&format!("{computer} may run commands for {minutes} minutes."))
            }
            DevAction::ShellApproveAndAuto { computer } => {
                s.pending.retain(|r| &r.computer != computer);
                s.auto_shell.push(format!("{computer} runs commands without asking for 8 hours (never as root)."));
                say(&format!("{computer} may run commands; its next requests are approved by themselves."))
            }
            DevAction::ShellDeny(c) => {
                s.pending.retain(|r| &r.computer != c);
                say(&format!("{c} was refused."))
            }
            DevAction::ShellAutoOff => {
                s.auto_shell.clear();
                say("Every computer must ask for approval again.")
            }
            DevAction::Disconnect(c) => say(&format!("{c} is disconnected.")),
            DevAction::RestartGrant { computer, on } => match s.computers.iter_mut().find(|c| &c.name == computer) {
                Some(c) => {
                    c.restart = on.then(|| RestartGrant { persist: false, text: "until developer mode is switched off".into() });
                    say(&format!("{computer} restart grant {}.", if *on { "on" } else { "off" }))
                }
                None => Err("No such computer.".into()),
            },
            DevAction::RestartKeep { computer, on } => match s.computers.iter_mut().find(|c| &c.name == computer) {
                Some(c) => {
                    c.restart = Some(RestartGrant { persist: *on, text: "kept".into() });
                    say("Kept until you switch it off.")
                }
                None => Err("No such computer.".into()),
            },
            DevAction::Trust { computer, level, hours } => match s.computers.iter_mut().find(|c| &c.name == computer) {
                Some(c) => {
                    c.trust = Some(Trust { patches: *level == TrustLevel::Patches, app: *level == TrustLevel::App, text: hours.map_or("until you switch it off".to_string(), |h| format!("for {h} h")) });
                    say(&format!("{computer} is trusted."))
                }
                None => Err("No such computer.".into()),
            },
            DevAction::TrustOff(name) => match s.computers.iter_mut().find(|c| &c.name == name) {
                Some(c) => {
                    c.trust = None;
                    say(&format!("{name} must ask for approval again."))
                }
                None => Err("No such computer.".into()),
            },
            DevAction::RemovePairing(name) => {
                s.computers.retain(|c| &c.name != name);
                say(&format!("{name} is removed."))
            }
            DevAction::SetSecretClass(on) => {
                if !s.dev_image {
                    return Err("This switch exists on developer images only.".into());
                }
                s.secret_class = *on;
                say("Secret-class cards switched.")
            }
            DevAction::SetWasmTiles(on) => {
                s.wasm_tiles = *on;
                say("WASM tiles switched.")
            }
            DevAction::SetCoreContract(on) => {
                s.core_contract = *on;
                say("The core contract channel switched.")
            }
            DevAction::SetRelay(on) => {
                if *on && s.relay_summary.is_empty() {
                    return Err("Give the relay's address first.".into());
                }
                s.relay = *on;
                say("The relay switched.")
            }
            DevAction::SetRelayPin(p) => {
                s.relay_pin = p.trim().to_string();
                say("The relay's certificate fingerprint is kept.")
            }
            DevAction::SetUiSocket(on) => {
                s.ui_socket = *on;
                say("The UI socket switched.")
            }
            DevAction::SetResume(on) => {
                s.resume = *on;
                say("Resume after a restart switched.")
            }
        }
    }
}

/// An in-memory Git page: rows the test sets, the answers of the calls recorded in `calls`.
#[derive(Clone)]
pub struct MemGitKeys {
    common: Arc<Mutex<Common>>,
    rows: Arc<Mutex<Vec<GitRow>>>,
    calls: Arc<Mutex<Vec<String>>>,
    test: Arc<Mutex<Option<(String, Result<String, String>)>>>,
    /// F-SDK-7804: a port that cannot test an unsaved connection (a test says so with `refuse_spec_test`).
    spec_test_refused: Arc<Mutex<bool>>,
    /// The texts a QR code was asked for, and whether the port refuses to make one (F-SDK-391).
    qr: Arc<Mutex<(Vec<String>, bool)>>,
    /// F-SDK-7804 (fifth step): whether the fake port sets the commit identity (`refuse_identity` makes it say it cannot).
    identity_refused: Arc<Mutex<bool>>,
    /// F-SDK-7804: the cluster's Gitea instances the fake lists, and whether it refuses to connect one.
    cluster: Arc<Mutex<(Vec<ClusterInstance>, bool)>>,
    /// D-FABLE-10: the certificate the fake server shows (`None`: the port cannot show one).
    cert: Arc<Mutex<Option<CertView>>>,
}

impl MemGitKeys {
    pub fn new() -> MemGitKeys {
        MemGitKeys { common: Arc::new(Mutex::new(Common { admin: true, ..Common::default() })), rows: Arc::default(), calls: Arc::default(), test: Arc::default(), spec_test_refused: Arc::default(), qr: Arc::default(), identity_refused: Arc::default(), cluster: Arc::default(), cert: Arc::default() }
    }

    /// D-FABLE-10: the certificate `peer_certificate` shows.
    pub fn set_certificate(&self, c: Option<CertView>) {
        *lock(&self.cert) = c;
    }

    /// F-SDK-7804 (fifth step): the fake port refuses to set the name and email of commits, as the default of the port does.
    pub fn refuse_identity(&self) {
        *lock(&self.identity_refused) = true;
    }

    /// F-SDK-7804: the instances `cluster_instances` lists.
    pub fn set_cluster(&self, list: Vec<ClusterInstance>) {
        lock(&self.cluster).0 = list;
    }

    /// F-SDK-7804: from now on `save_cluster_connection` refuses, as the default of the port does.
    pub fn refuse_cluster_save(&self) {
        lock(&self.cluster).1 = true;
    }

    /// The texts a QR code was asked for, in order.
    pub fn qr_asked(&self) -> Vec<String> {
        lock(&self.qr).0.clone()
    }

    /// From now on `qr_of` answers `None` (a port that cannot make a code).
    pub fn refuse_qr(&self) {
        lock(&self.qr).1 = true;
    }

    pub fn set_rows(&self, rows: Vec<GitRow>) {
        *lock(&self.rows) = rows;
    }

    /// F-SDK-7804: from now on `start_test_spec` refuses, as a port that cannot test before saving does.
    pub fn refuse_spec_test(&self) {
        *lock(&self.spec_test_refused) = true;
    }

    /// The answer `poll_test` gives next (as if the worker had finished).
    pub fn finish_test(&self, id: &str, r: Result<String, String>) {
        *lock(&self.test) = Some((id.to_string(), r));
    }

    pub fn calls(&self) -> Vec<String> {
        lock(&self.calls).clone()
    }

    pub fn audit_lines(&self) -> Vec<(String, String)> {
        lock(&self.common).audit.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        lock(&self.common).copied.clone()
    }

    fn note(&self, what: String) {
        lock(&self.calls).push(what);
    }
}

impl Default for MemGitKeys {
    fn default() -> Self {
        MemGitKeys::new()
    }
}

impl AreaPort for MemGitKeys {
    fn is_admin(&self) -> bool {
        lock(&self.common).admin
    }
    fn audit(&self, action: &str, detail: &str) {
        lock(&self.common).audit.push((action.into(), detail.into()));
    }
    fn copy(&self, text: &str) {
        lock(&self.common).copied.push(text.into());
    }
}

impl GitKeysPort for MemGitKeys {
    fn cluster_instances(&self) -> Vec<ClusterInstance> {
        lock(&self.cluster).0.clone()
    }
    fn save_cluster_connection(&self, instance: &str, name: &str) -> Result<String, String> {
        if lock(&self.cluster).1 {
            return Err("This page cannot connect the Gitea of this computer's cluster yet: use Platform services.".into());
        }
        self.note(format!("cluster-save {instance} {name}"));
        Ok(format!("Connected {name}."))
    }
    fn qr_of(&self, text: &str) -> Option<Qr> {
        let mut q = lock(&self.qr);
        q.0.push(text.to_string());
        // a made-up 21 by 21 pattern: the real port encodes the text
        (!q.1).then(|| Qr { size: 21, bits: (0..21 * 21).map(|i| (i * 7 + text.len()) % 3 == 0).collect() })
    }

    fn rows(&self) -> Vec<GitRow> {
        lock(&self.rows).clone()
    }

    fn key_ids(&self) -> Vec<String> {
        lock(&self.rows).iter().filter_map(|r| if let GitRow::Key { id, .. } = r { Some(id.clone()) } else { None }).collect()
    }

    fn generate(&self, name: &str, comment: &str) -> Result<String, String> {
        self.note(format!("generate {name} {comment}"));
        if name.is_empty() {
            return Err("A key needs a name.".into());
        }
        if self.key_ids().iter().any(|k| k == name) {
            return Err(format!("A key called {name} exists already."));
        }
        lock(&self.rows).push(GitRow::Key { id: name.into(), fingerprint: "SHA256:AbCdEfGhIjKlMnOp".into(), public: format!("ssh-ed25519 AAAA {comment}"), short: "ed25519 AbCdEfGh...KlMnOp".into(), passphrase: false, remembered: false, used_by: vec![] });
        Ok(format!("Made the key {name}."))
    }

    fn import(&self, name: &str, key: &str, passphrase: &str, remember: bool) -> Result<String, String> {
        self.note(format!("import {name} {} pass={} remember={remember}", if key.starts_with('/') { "file" } else { "text" }, !passphrase.is_empty()));
        if !key.contains("PRIVATE KEY") && !key.starts_with('/') {
            return Err("That is not an OpenSSH private key.".into());
        }
        lock(&self.rows).push(GitRow::Key { id: name.into(), fingerprint: "SHA256:ImPoRtEdKeY0000".into(), public: "ssh-ed25519 BBBB imported".into(), short: "ed25519 ImPoRtEd...Y0000".into(), passphrase: !passphrase.is_empty(), remembered: remember, used_by: vec![] });
        Ok(format!("Imported the key {name}."))
    }

    fn unlock(&self, id: &str, passphrase: &str, remember: bool) -> Result<String, String> {
        self.note(format!("unlock {id} {remember}"));
        if passphrase == "wrong" {
            return Err("That passphrase does not open the key.".into());
        }
        Ok(format!("The key {id} is unlocked."))
    }

    fn delete_key(&self, id: &str) -> Result<String, String> {
        self.note(format!("delete {id}"));
        lock(&self.rows).retain(|r| !matches!(r, GitRow::Key { id: k, .. } if k == id));
        Ok(format!("Deleted the key {id}."))
    }

    fn set_host_key(&self, host: &str, key: &str) -> Result<String, String> {
        self.note(format!("hostkey {host} {key}"));
        Ok(format!("{host} uses {}.", if key.is_empty() { "no key" } else { key }))
    }

    fn set_token(&self, host: &str, user: &str, token: &str) -> Result<String, String> {
        self.note(format!("token {host} {user} len={}", token.len()));
        if token.is_empty() {
            return Err("A token is empty.".into());
        }
        Ok(format!("The token for {host} is in your vault."))
    }

    fn remove_host_rule(&self, host: &str) -> Result<String, String> {
        self.note(format!("rule-remove {host}"));
        lock(&self.rows).retain(|r| !matches!(r, GitRow::Host { host: h, .. } if h == host));
        Ok(format!("Removed the key and token of {host}."))
    }

    fn forget_known(&self, host: &str, port: u16) -> Result<String, String> {
        self.note(format!("forget {host}:{port}"));
        lock(&self.rows).retain(|r| !matches!(r, GitRow::Known { host: h, port: p, .. } if h == host && *p == port));
        Ok(format!("Forgot the key of {host}."))
    }

    fn set_default(&self, id: &str) -> Result<String, String> {
        self.note(format!("default {id}"));
        for r in lock(&self.rows).iter_mut() {
            if let GitRow::Conn { id: i, default, .. } = r {
                *default = i == id;
            }
        }
        Ok("It is now the default for new workspaces.".into())
    }

    fn remove_connection(&self, id: &str) -> Result<String, String> {
        self.note(format!("conn-remove {id}"));
        lock(&self.rows).retain(|r| !matches!(r, GitRow::Conn { id: i, .. } if i == id));
        Ok("Removed the connection.".into())
    }

    fn set_commit_identity(&self, name: &str, email: &str) -> Result<String, String> {
        self.note(format!("identity {name} {email}"));
        if *lock(&self.identity_refused) {
            return Err("This page cannot set the name and email of commits yet: leave both empty, or set them in the git settings of this computer.".into());
        }
        Ok(format!("The commits carry {name} <{email}>."))
    }
    fn save_connection(&self, spec: &ConnSpec) -> Result<String, String> {
        self.note(format!("conn-save {:?} {} {} method={} token={}", spec.id, spec.name, spec.url, spec.method, !spec.token.is_empty()));
        if spec.name.is_empty() || spec.url.is_empty() {
            return Err("A connection needs a name and an address.".into());
        }
        if let Some(pin) = &spec.pin {
            // D-FABLE-10: the pin is kept only for the host and port it was given for, and only while the server still shows that certificate
            let shown = self.peer_certificate(&spec.url).map_err(|e| format!("The certificate you trusted could not be checked: {e}"))?;
            check_pin(&spec.url, pin, &shown)?;
            self.note(format!("pin {}:{} {}", pin.host, pin.port, pin.fingerprint));
        }
        let id = spec.id.clone().unwrap_or_else(|| spec.name.to_lowercase());
        let row = GitRow::Conn { id: id.clone(), name: spec.name.clone(), detail: format!("{} . {}", spec.url, spec.account), tested: None, default: false, notes: vec![] };
        let mut rows = lock(&self.rows);
        match rows.iter().position(|r| matches!(r, GitRow::Conn { id: i, .. } if *i == id)) {
            Some(i) => rows[i] = row,
            None => rows.insert(0, row),
        }
        Ok(format!("Connected {}.", spec.name))
    }

    fn start_test(&self, id: &str) -> Result<String, String> {
        self.note(format!("test {id}"));
        Ok(format!("Testing {id}..."))
    }

    fn start_test_spec(&self, spec: &ConnSpec) -> Result<String, String> {
        if lock(&self.spec_test_refused).clone() {
            return Err("This connection cannot be tried before it is saved: save it, then press Test.".into());
        }
        if let Some(pin) = &spec.pin {
            let shown = self.peer_certificate(&spec.url).map_err(|e| format!("The certificate you trusted could not be checked: {e}"))?;
            check_pin(&spec.url, pin, &shown)?;
        }
        self.note(format!("test-spec {} {} method={} token={}", spec.name, spec.url, spec.method, !spec.token.is_empty()));
        Ok(format!("Testing {}...", spec.name))
    }

    fn poll_test(&self) -> Option<(String, Result<String, String>)> {
        lock(&self.test).take()
    }

    fn peer_certificate(&self, _url: &str) -> Result<CertView, String> {
        lock(&self.cert).clone().ok_or_else(|| "This page cannot show the certificate of a server yet.".to_string())
    }
}

/// An in-memory USB-C page: a report the test sets, jobs that finish at once (and are recorded), a config.
#[derive(Clone)]
pub struct MemUsbc {
    common: Arc<Mutex<Common>>,
    report: Arc<Mutex<Option<UsbReport>>>,
    config: Arc<Mutex<UsbConfig>>,
    jobs: Arc<Mutex<Vec<UsbJob>>>,
    running: Arc<Mutex<Option<String>>>,
    note: Arc<Mutex<Option<(bool, String)>>>,
    save_error: Arc<Mutex<Option<String>>>,
}

impl MemUsbc {
    pub fn new() -> MemUsbc {
        MemUsbc { common: Arc::new(Mutex::new(Common { admin: true, ..Common::default() })), report: Arc::default(), config: Arc::default(), jobs: Arc::default(), running: Arc::default(), note: Arc::default(), save_error: Arc::default() }
    }

    pub fn set_admin(&self, on: bool) {
        lock(&self.common).admin = on;
    }

    pub fn set_report(&self, r: Option<UsbReport>) {
        *lock(&self.report) = r;
    }

    /// Say a job is running (as the real port's worker does) until `set_running(None)`.
    pub fn set_running(&self, what: Option<&str>) {
        *lock(&self.running) = what.map(str::to_string);
    }

    pub fn fail_save_with(&self, why: Option<&str>) {
        *lock(&self.save_error) = why.map(str::to_string);
    }

    pub fn jobs(&self) -> Vec<UsbJob> {
        lock(&self.jobs).clone()
    }

    pub fn audit_lines(&self) -> Vec<(String, String)> {
        lock(&self.common).audit.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        lock(&self.common).copied.clone()
    }

    pub fn config_now(&self) -> UsbConfig {
        *lock(&self.config)
    }
}

impl Default for MemUsbc {
    fn default() -> Self {
        MemUsbc::new()
    }
}

impl AreaPort for MemUsbc {
    fn is_admin(&self) -> bool {
        lock(&self.common).admin
    }
    fn audit(&self, action: &str, detail: &str) {
        lock(&self.common).audit.push((action.into(), detail.into()));
    }
    fn copy(&self, text: &str) {
        lock(&self.common).copied.push(text.into());
    }
}

impl UsbcPort for MemUsbc {
    fn report(&self) -> Option<UsbReport> {
        lock(&self.report).clone()
    }
    fn config(&self) -> UsbConfig {
        *lock(&self.config)
    }
    fn save_config(&self, c: &UsbConfig) -> Result<(), String> {
        if let Some(e) = lock(&self.save_error).clone() {
            return Err(e);
        }
        *lock(&self.config) = *c;
        Ok(())
    }
    fn start(&self, job: &UsbJob) {
        if lock(&self.running).is_some() {
            return;
        }
        lock(&self.jobs).push(job.clone());
        if matches!(job, UsbJob::Speed) {
            *lock(&self.note) = Some((true, "1.20 Gbit/s".into()));
        }
    }
    fn running(&self) -> Option<String> {
        lock(&self.running).clone()
    }
    fn note(&self) -> Option<(bool, String)> {
        lock(&self.note).clone()
    }
    fn diagnostic(&self) -> Option<String> {
        self.report().map(|r| format!("usb-c diagnostic: {}", r.last))
    }
}

impl ShellRequest {
    /// A developer-namespace card: answered once, never a time on a shell.
    pub fn is_kube(&self) -> bool {
        self.kind == "kube" || self.kind.starts_with("kube.")
    }

    /// What the person is told this request asks.
    pub fn words(&self) -> String {
        let what = match self.kind.as_str() {
            "kube.create" => "make a namespace of its own on this device's cluster",
            "kube.reveal" => "READ the values of a Secret of its namespace back to its computer",
            "kube.delete" => "have the cluster namespace of the unpaired computer deleted, with everything in it",
            "kube.share" => "share a folder of one of its volume claims as a read-only network folder",
            _ => "use the cluster of this device",
        };
        format!("{} asks to {what}.{}", self.computer, if self.why.is_empty() { String::new() } else { format!(" - {}", self.why) })
    }
}

// ---- Hands-off ------------------------------------------------------------------------------------------------------------------------

/// One workspace of the person the Hands-off page offers: its name and its folder (the core's word for it; the folder is what the Hands-off port is opened on).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceChoice {
    pub name: String,
    pub folder: String,
}

/// What the Hands-off page asks of the machine (F-IDE-105): the person's workspaces, and the Hands-off port of one of them. The port of a workspace is the
/// one the AI IDE uses (`iyakki_ui_sdk::handsoff::HandsOffPort`): the core decides who may change it and asks every time (the question, then the person's
/// yes); the page only lists and opens. The real implementation is the shell adapter's, over the core's work and Hands-off facets.
pub trait HandsOffPagePort: AreaPort {
    /// The person's workspaces, or the sentence that says why they cannot be listed.
    fn workspaces(&mut self) -> Result<Vec<WorkspaceChoice>, String>;
    /// The Hands-off port of the workspace in this folder, or the sentence that says why it cannot be opened.
    fn open(&mut self, folder: &str) -> Result<Box<dyn iyakki_ui_sdk::handsoff::HandsOffPort>, String>;
}

/// One in-memory Hands-off setting that a page's view and the test share.
struct SharedHandsOff(Arc<Mutex<iyakki_ui_sdk::handsoff::MemHandsOff>>);

impl iyakki_ui_sdk::handsoff::HandsOffPort for SharedHandsOff {
    fn state(&mut self) -> Result<iyakki_ui_sdk::handsoff::HandsOffState, iyakki_ui_sdk::handsoff::HandsOffError> {
        lock(&self.0).state()
    }
    fn propose(&mut self, on: bool, secrets: &[String], namespace: Option<&str>) -> Result<iyakki_ui_sdk::handsoff::HandsOffAsk, iyakki_ui_sdk::handsoff::HandsOffError> {
        lock(&self.0).propose(on, secrets, namespace)
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, iyakki_ui_sdk::handsoff::HandsOffError> {
        lock(&self.0).decide(call, approve)
    }
}

/// An in-memory Hands-off page: workspaces the test adds, each with its own in-memory Hands-off setting that follows the core's rules.
#[derive(Clone)]
pub struct MemHandsOffPage {
    common: Arc<Mutex<Common>>,
    spaces: Arc<Mutex<Vec<(WorkspaceChoice, Arc<Mutex<iyakki_ui_sdk::handsoff::MemHandsOff>>)>>>,
    listing_error: Arc<Mutex<Option<String>>>,
    admin: bool,
    trusted: bool,
    vault: Vec<String>,
    opened: Arc<Mutex<Vec<String>>>,
}

impl MemHandsOffPage {
    pub fn new(admin: bool, trusted: bool, vault: &[&str]) -> MemHandsOffPage {
        MemHandsOffPage { common: Arc::new(Mutex::new(Common { admin, ..Common::default() })), spaces: Arc::default(), listing_error: Arc::default(), admin, trusted, vault: vault.iter().map(|s| s.to_string()).collect(), opened: Arc::default() }
    }

    pub fn add_workspace(&self, name: &str, folder: &str) {
        let names: Vec<&str> = self.vault.iter().map(String::as_str).collect();
        lock(&self.spaces).push((WorkspaceChoice { name: name.into(), folder: folder.into() }, Arc::new(Mutex::new(iyakki_ui_sdk::handsoff::MemHandsOff::new(self.admin, self.trusted, &names)))));
    }

    pub fn fail_listing_with(&self, why: Option<&str>) {
        *lock(&self.listing_error) = why.map(str::to_string);
    }

    /// What the core holds for the workspace in this folder now.
    pub fn state_of(&self, folder: &str) -> Option<iyakki_ui_sdk::handsoff::HandsOffState> {
        lock(&self.spaces).iter().find(|(w, _)| w.folder == folder).map(|(_, s)| lock(s).state.clone())
    }

    /// The folders the page opened a port on, in order.
    pub fn opened(&self) -> Vec<String> {
        lock(&self.opened).clone()
    }
}

impl AreaPort for MemHandsOffPage {
    fn is_admin(&self) -> bool {
        lock(&self.common).admin
    }
    fn audit(&self, action: &str, detail: &str) {
        lock(&self.common).audit.push((action.into(), detail.into()));
    }
    fn copy(&self, text: &str) {
        lock(&self.common).copied.push(text.into());
    }
}

impl HandsOffPagePort for MemHandsOffPage {
    fn workspaces(&mut self) -> Result<Vec<WorkspaceChoice>, String> {
        if let Some(e) = lock(&self.listing_error).clone() {
            return Err(e);
        }
        Ok(lock(&self.spaces).iter().map(|(w, _)| w.clone()).collect())
    }
    fn open(&mut self, folder: &str) -> Result<Box<dyn iyakki_ui_sdk::handsoff::HandsOffPort>, String> {
        let s = lock(&self.spaces).iter().find(|(w, _)| w.folder == folder).map(|(_, s)| s.clone()).ok_or_else(|| "that workspace is not in your list".to_string())?;
        lock(&self.opened).push(folder.to_string());
        Ok(Box::new(SharedHandsOff(s)))
    }
}
