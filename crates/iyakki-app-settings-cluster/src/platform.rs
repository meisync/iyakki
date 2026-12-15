//! Settings -> Platform services as a `SettingsPanel` (deep link `tab:platform`; F-SDK-3701, second slice of the old `platform_services.rs`): the services the
//! platform can run (Gitea, the private store, ...) with what is installed of each and where it runs, a details line, and start or stop of an installed service.
//! For administrators; start and stop ask first, name the instance and are audited (`platform.start`, `platform.stop`, a refusal as `settings.denied`).
//!
//! Not on this page yet (the old page's 2503-line wizard, which needs its own port over the core's `PlatformApi`): deploying a new service (the choice of a
//! cluster, the options made from the service's schema, the exact plan, the progress), Connect to an existing service and
//! Connect a workspace (Upgrade and Remove are on the page now: `u`, `x`, `X`; each asks first, is audited and says what happens to the data). The page says so on its face. To remove the slice: delete this file, `platform_tests.rs`, the `PlatformPort` section of `ports.rs` and the lines of `lib.rs`.
//!
//! Keys: Up and Down choose a line (a service, or an installed instance under it), `i` or Enter the details line, `b` stop a running instance or start a stopped
//! one (asks first), `k` back up an installed instance (asks first with what will be copied; audited `platform.backup`), `u` upgrade an installed instance (asks first), `x` remove it keeping its data, `X` remove it and delete its data (a danger card), `o` open the instance's page in the Browser, `r` read again, Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self, CardSpec, Ink as SInk, Tone as STone};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::kit::{Frame, Got};
use crate::ports::{PlatformCluster, PlatformInstance, PlatformOption, PlatformOptionKind, PlatformPort, PlatformService, FOUND_UNMANAGED};
use iyakki_ui_sdk::modalform::ModalForm;
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "platform services gitea git private store registry deploy install upgrade backup remove connect workspace stop start k3s cluster";

/// How many lines of the progress of a deploy the page keeps.
const PROGRESS_LINES: usize = 6;

const A_FORM: u32 = crate::kit::A_FORM;

/// What a form of this page is for.
#[derive(Clone, Debug)]
enum FormKind {
    /// The cluster to deploy this service on (the clusters that can be used now).
    Deploy(String, Vec<PlatformCluster>, bool),
    /// The options of the service made from its schema, for the cluster chosen before.
    Options(String, PlatformCluster, Vec<PlatformOption>),
    /// The address and the token of a service that already runs.
    Connect(Vec<PlatformCluster>),
    /// The workspace (and the repository name) to connect to this installed git service.
    Workspace(String, Vec<String>),
}

/// A connect the card asks about: the token is held only until the card is answered, then overwritten.
struct ConnectAsk {
    address: String,
    token: String,
    cluster: Option<String>,
    namespace: String,
}

impl Drop for ConnectAsk {
    fn drop(&mut self) {
        let n = self.token.len();
        self.token.clear();
        self.token.extend(std::iter::repeat_n('\0', n));
        self.token.clear();
    }
}

/// What a control of a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PDo {
    Menu,
    Details,
    Open,
    StartStop,
    Backup,
    Upgrade,
    Remove(bool),
    Deploy,
    DeployWith,
    ConnectWorkspace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the line at this index: it acts on THAT service or instance.
    Card(usize, PDo),
    Row(usize),
    Details,
    Open,
    StartStop,
    Backup,
    Upgrade,
    /// Remove the chosen instance; `true` deletes its data too.
    Remove(bool),
    /// Choose a cluster and deploy the chosen service (or the service of the chosen instance).
    Deploy,
    /// The same, and the options of the service are asked too.
    DeployWith,
    /// Connect a service that already runs.
    Connect,
    /// Connect one of the person's workspaces to the chosen git service.
    ConnectWorkspace,
    Look,
}

/// One selectable line: a service, or one installed instance of the service above it.
#[derive(Clone, Debug)]
enum Line {
    Service(usize),
    Instance(usize, usize),
}

pub struct PlatformPanel {
    port: Box<dyn PlatformPort>,
    fr: Frame<Act, FormKind>,
    /// The deploy a card asks about: the service and the cluster id.
    deploy_of: Option<(String, String, Vec<(String, String)>)>,
    /// The deploy that runs now (what the page says) and the last lines of its progress.
    running: Option<String>,
    progress: Vec<String>,
    /// The connect a card asks about.
    connect_of: Option<ConnectAsk>,
    /// The workspace connect a card asks about: the instance, the workspace and the repository name (empty: the workspace's).
    workspace_of: Option<(String, String, String)>,
    /// The instance a card is about, and whether it will be started (`true`) or stopped (`false`).
    asked: Option<(String, bool)>,
    /// The instance a backup card is about.
    backup_of: Option<String>,
    /// The instance an upgrade card is about.
    upgrade_of: Option<String>,
    /// The instance a remove card is about, and whether its data goes too.
    remove_of: Option<(String, bool)>,
    /// The line whose menu is open.
    menu: Option<usize>,
}

impl PlatformPanel {
    pub fn new(port: Box<dyn PlatformPort>) -> PlatformPanel {
        PlatformPanel { port, fr: Frame::new(), deploy_of: None, running: None, progress: Vec::new(), connect_of: None, workspace_of: None, asked: None, backup_of: None, upgrade_of: None, remove_of: None, menu: None }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }
    pub fn selected(&self) -> usize {
        self.fr.sel
    }
    pub fn asking(&self) -> bool {
        self.fr.asking()
    }
    /// A form (the choice of a cluster, the address of a service to connect) is open.
    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }
    /// The title and the words of the open card.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    fn lines(services: &[PlatformService]) -> Vec<Line> {
        let mut v = Vec::new();
        for (i, s) in services.iter().enumerate() {
            v.push(Line::Service(i));
            for j in 0..s.instances.len() {
                v.push(Line::Instance(i, j));
            }
        }
        v
    }

    /// How many instances IYAKKI installed and how many the cluster runs without a record of ours (KI-4026).
    fn counts(s: &PlatformService) -> (usize, usize) {
        let seen = s.instances.iter().filter(|i| Self::unmanaged(i)).count();
        (s.instances.len() - seen, seen)
    }

    fn unmanaged(i: &PlatformInstance) -> bool {
        i.state.starts_with(FOUND_UNMANAGED)
    }

    fn chosen(&self) -> Option<(PlatformService, Line)> {
        let services = self.port.services().ok()?;
        let line = Self::lines(&services).get(self.fr.sel).cloned()?;
        let i = match line {
            Line::Service(i) | Line::Instance(i, _) => i,
        };
        Some((services[i].clone(), line))
    }

    /// The address to open for an instance, or why there is none.
    fn page_of(i: &crate::ports::PlatformInstance) -> Result<String, String> {
        let Some(url) = i.url.as_deref().filter(|u| !u.trim().is_empty()) else { return Err(format!("{} has no page to open.", i.name)) };
        if !i.state.starts_with("running") {
            return Err(format!("{} is {}: start it first, then open its page.", i.name, i.state));
        }
        Ok(url.to_string())
    }

    /// Starting and stopping are for administrators; the refusal is audited.
    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.port.audit("settings.denied", "Platform services");
        self.fr.fail("Only administrators start or stop platform services.");
        false
    }

    /// A control of line `n`: the focus moves to that line first, then the old action runs on it.
    fn at(&mut self, n: usize, d: PDo) {
        self.fr.sel = n;
        let was = self.menu.take();
        match d {
            PDo::Menu => self.menu = if was == Some(n) { None } else { Some(n) },
            PDo::Details => self.act(Act::Details),
            PDo::Open => self.act(Act::Open),
            PDo::StartStop => self.act(Act::StartStop),
            PDo::Backup => self.act(Act::Backup),
            PDo::Upgrade => self.act(Act::Upgrade),
            PDo::Remove(d) => self.act(Act::Remove(d)),
            PDo::Deploy => self.act(Act::Deploy),
            PDo::DeployWith => self.act(Act::DeployWith),
            PDo::ConnectWorkspace => self.act(Act::ConnectWorkspace),
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::Card(n, d) = a {
            return self.at(n, d);
        }
        self.menu = None;
        match a {
            Act::Card(..) => {}
            Act::Row(i) => self.fr.sel = i,
            Act::Look => self.fr.ok("Read the services again."),
            Act::Deploy => {
                let Some((s, _)) = self.chosen() else { return };
                if !self.admin() {
                    return;
                }
                self.deploy_form(&s.id, false);
            }
            Act::DeployWith => {
                let Some((s, _)) = self.chosen() else { return };
                if !self.admin() {
                    return;
                }
                self.deploy_form(&s.id, true);
            }
            Act::Connect => {
                if !self.admin() {
                    return;
                }
                self.connect_form("");
            }
            Act::ConnectWorkspace => {
                let Some((s, Line::Instance(_, j))) = self.chosen() else { return self.fr.fail("Choose an installed instance under the service first (Down).") };
                if !self.admin() {
                    return;
                }
                let i = &s.instances[j];
                if Self::unmanaged(i) {
                    return self.fr.fail(format!("{} is {FOUND_UNMANAGED}: connect it first, then a workspace can be connected to it.", i.name));
                }
                match self.port.workspace_names() {
                    Ok(names) if names.is_empty() => self.fr.fail("You have no workspace yet: open a folder in the AI IDE first."),
                    Ok(names) => {
                        let shown: Vec<&str> = names.iter().map(String::as_str).collect();
                        let f = ModalForm::new(A_FORM, &format!("Connect a workspace to {}", i.name)).choice("Workspace", &shown, 0, "the repository is made for this one").text("Repository", "", "empty: named after the workspace");
                        self.fr.open_form(f, FormKind::Workspace(i.name.clone(), names));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Details => {
                let Some((s, line)) = self.chosen() else { return };
                match line {
                    Line::Service(_) => self.fr.ok(format!("{}: {} ({})", s.title, s.description, s.kind)),
                    Line::Instance(_, j) => {
                        let i = &s.instances[j];
                        let url = i.url.as_deref().map(|u| format!(" Its page is {u}.")).unwrap_or_default();
                        self.fr.ok(format!("{} is a {} on {}, {}.{url}", i.name, s.title, i.cluster, i.state));
                    }
                }
            }
            Act::Open => {
                let Some((s, line)) = self.chosen() else { return };
                let Line::Instance(_, j) = line else { return self.fr.fail("Choose an installed instance under the service first (Down).") };
                match Self::page_of(&s.instances[j]) {
                    Ok(url) => {
                        self.fr.request(Open::App("browser".into(), format!("newtab:{url}")));
                        self.fr.ok(format!("Opening the page of {} ({url}) in the Browser.", s.instances[j].name));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Backup => {
                let Some((s, Line::Instance(_, j))) = self.chosen() else { return self.fr.fail("Choose an installed instance under the service first (Down).") };
                if !self.admin() {
                    return;
                }
                let i = &s.instances[j];
                if Self::unmanaged(i) {
                    return self.fr.fail(format!("{} is {FOUND_UNMANAGED}: IYAKKI does not back it up. Use its own tools or connect it first.", i.name));
                }
                match self.port.backup_preview(&i.name) {
                    Ok(words) => {
                        self.backup_of = Some(i.name.clone());
                        self.fr.ask(a, &format!("Back up {}?", i.name), &words, "Back up", false);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Upgrade => {
                let Some((s, Line::Instance(_, j))) = self.chosen() else { return self.fr.fail("Choose an installed instance under the service first (Down).") };
                if !self.admin() {
                    return;
                }
                let i = &s.instances[j];
                if Self::unmanaged(i) {
                    return self.fr.fail(format!("{} is {FOUND_UNMANAGED}: IYAKKI does not upgrade it. Use its own tools or connect it first.", i.name));
                }
                match self.port.upgrade_preview(&i.name) {
                    Ok(words) => {
                        self.upgrade_of = Some(i.name.clone());
                        self.fr.ask(a, &format!("Upgrade {}?", i.name), &words, "Upgrade", false);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Remove(delete_data) => {
                let Some((s, Line::Instance(_, j))) = self.chosen() else { return self.fr.fail("Choose an installed instance under the service first (Down).") };
                if !self.admin() {
                    return;
                }
                let i = &s.instances[j];
                if Self::unmanaged(i) {
                    return self.fr.fail(format!("{} is {FOUND_UNMANAGED}: IYAKKI does not remove it. Use its own tools (for example kubectl) or connect it first.", i.name));
                }
                match self.port.remove_preview(&i.name, delete_data) {
                    Ok(words) => {
                        self.remove_of = Some((i.name.clone(), delete_data));
                        let (title, ok) = if delete_data { (format!("Remove {} and delete its data?", i.name), "Remove and delete data") } else { (format!("Remove {}?", i.name), "Remove") };
                        self.fr.ask(a, &title, &words, ok, delete_data);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::StartStop => {
                let Some((s, line)) = self.chosen() else { return };
                let Line::Instance(_, j) = line else { return self.fr.fail("Choose an installed instance under the service first (Down).") };
                if !self.admin() {
                    return;
                }
                let i = &s.instances[j];
                if Self::unmanaged(i) {
                    return self.fr.fail(format!("{} is {FOUND_UNMANAGED}: IYAKKI does not start or stop it. Use its own tools (for example kubectl) or connect it first.", i.name));
                }
                let start = !i.state.starts_with("running");
                self.asked = Some((i.name.clone(), start));
                if start {
                    self.fr.ask(a, &format!("Start {}?", i.name), &format!("{} starts again on {}; its data was kept.", s.title, i.cluster), "Start", false);
                } else {
                    self.fr.ask(a, &format!("Stop {}?", i.name), &format!("{} stops on {}; its data stays and you can start it again.", s.title, i.cluster), "Stop", false);
                }
            }
        }
    }

    /// The clusters a service can be put on now; why not, in words, when none can be used.
    fn usable(&mut self) -> Option<Vec<PlatformCluster>> {
        let all = match self.port.clusters() {
            Ok(c) => c,
            Err(e) => {
                self.fr.fail(e);
                return None;
            }
        };
        let (ok, no): (Vec<_>, Vec<_>) = all.into_iter().partition(|c| c.refusal.is_none());
        if ok.is_empty() {
            let why: Vec<String> = no.iter().map(|c| c.refusal.clone().unwrap_or_default()).collect();
            self.fr.fail(if why.is_empty() { "There is no cluster to put a service on: add one under Clusters first.".to_string() } else { why.join(" ") });
            return None;
        }
        Some(ok)
    }

    /// Step one of the deploy wizard: which cluster (only a usable one is offered).
    fn deploy_form(&mut self, service: &str, with_options: bool) {
        let Some(ok) = self.usable() else { return };
        let names: Vec<&str> = ok.iter().map(|c| c.name.as_str()).collect();
        let f = ModalForm::new(A_FORM, "Deploy on which cluster?").choice("Cluster", &names, 0, "you see the exact plan next");
        self.fr.open_form(f, FormKind::Deploy(service.to_string(), ok, with_options));
    }

    /// The card of a deploy: the exact plan, and a yes starts it.
    fn ask_deploy(&mut self, service: &str, c: &PlatformCluster, options: Vec<(String, String)>, words: &str) {
        let title = self.port.services().ok().and_then(|v| v.into_iter().find(|x| x.id == service)).map(|x| x.title).unwrap_or_else(|| service.to_string());
        self.deploy_of = Some((service.to_string(), c.id.clone(), options));
        self.fr.ask(Act::Deploy, &format!("Deploy {title} on {}?", c.name), words, "Deploy", false);
    }

    /// Step two of the wizard: one field for each option of the service's schema. A field left empty is the usual value (shown as the hint).
    /// `again` is the form the person filled and the core refused, in the core's words.
    fn options_form(&mut self, service: &str, c: PlatformCluster, defs: Vec<PlatformOption>, again: Option<(ModalForm, String)>) {
        if let Some((form, why)) = again {
            return self.fr.refuse(FormKind::Options(service.to_string(), c, defs), form, &why);
        }
        let mut f = ModalForm::new(A_FORM, &format!("Options of {service} on {}", c.name));
        for d in &defs {
            f = match &d.kind {
                PlatformOptionKind::Choice(names) => {
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    let at = names.iter().position(|n| *n == d.default).unwrap_or(0);
                    f.choice(&d.label, &names, at, &d.help)
                }
                PlatformOptionKind::Bool => f.choice(&d.label, &["no", "yes"], usize::from(matches!(d.default.as_str(), "true" | "yes")), &d.help),
                _ => f.text(&d.label, "", &if d.default.is_empty() { d.help.clone() } else { format!("{} (usual: {})", d.help, d.default) }),
            };
        }
        self.fr.open_form(f, FormKind::Options(service.to_string(), c, defs));
    }

    /// The form of Connect to an existing service; the address may be given by the chat, the token never is.
    fn connect_form(&mut self, address: &str) {
        let Some(ok) = self.usable_or_outside() else { return };
        let mut names = vec!["Outside any cluster"];
        names.extend(ok.iter().map(|c| c.name.as_str()));
        let f = ModalForm::new(A_FORM, "Connect to a service that already runs")
            .text("Address", address, "https://git.example.org")
            .secret("Access token", "made in the service; it goes to your vault and is never shown")
            .choice("Where it runs", &names, 0, "")
            .text("Namespace", "", "only when it runs in a cluster");
        self.fr.open_form(f, FormKind::Connect(ok));
    }

    /// The usable clusters for a connect; a service outside any cluster needs none, so an unreadable list is not an error here.
    fn usable_or_outside(&mut self) -> Option<Vec<PlatformCluster>> {
        Some(self.port.clusters().unwrap_or_default().into_iter().filter(|c| c.refusal.is_none()).collect())
    }

    fn submit(&mut self, kind: FormKind, mut form: ModalForm) {
        match kind {
            FormKind::Workspace(instance, names) => {
                let Some(ws) = names.get(form.choice_of(0)).cloned() else { return self.fr.fail("Choose a workspace.") };
                let repo = form.value(1).trim().to_string();
                match self.port.connect_workspace_preview(&instance, &ws, &repo) {
                    Ok(words) => {
                        self.workspace_of = Some((instance.clone(), ws.clone(), repo));
                        self.fr.ask(Act::ConnectWorkspace, &format!("Connect {ws} to {instance}?"), &words, "Connect", false);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            FormKind::Deploy(service, ok, true) => {
                let Some(c) = ok.get(form.choice_of(0)) else { return self.fr.fail("Choose a cluster.") };
                match self.port.deploy_options(&service) {
                    Ok(defs) => self.options_form(&service, c.clone(), defs, None),
                    Err(e) => self.fr.fail(e),
                }
            }
            FormKind::Options(service, c, defs) => {
                let mut changed: Vec<(String, String)> = Vec::new();
                for (i, d) in defs.iter().enumerate() {
                    let v = match &d.kind {
                        PlatformOptionKind::Choice(names) => names.get(form.choice_of(i)).cloned().unwrap_or_default(),
                        PlatformOptionKind::Bool => (if form.choice_of(i) == 1 { "true" } else { "false" }).to_string(),
                        _ => form.value(i).trim().to_string(),
                    };
                    if !v.is_empty() && v != d.default {
                        changed.push((d.key.clone(), v));
                    }
                }
                match self.port.deploy_preview_with(&service, &c.id, &changed) {
                    Ok(words) => self.ask_deploy(&service, &c, changed, &words),
                    Err(e) => self.options_form(&service, c, defs, Some((form, e))),
                }
            }
            FormKind::Deploy(service, ok, false) => {
                let Some(c) = ok.get(form.choice_of(0)) else { return self.fr.fail("Choose a cluster.") };
                match self.port.deploy_preview(&service, &c.id) {
                    Ok(words) => self.ask_deploy(&service, c, Vec::new(), &words),
                    Err(e) => self.fr.fail(e),
                }
            }
            FormKind::Connect(ok) => {
                let (address, token, ns) = (form.value(0).trim().to_string(), form.value(1), form.value(3).trim().to_string());
                let choice = form.choice_of(2);
                if !(address.starts_with("http://") || address.starts_with("https://")) {
                    return self.fr.refuse(FormKind::Connect(ok), form, "The address starts with http:// or https://.");
                }
                if token.trim().is_empty() {
                    return self.fr.refuse(FormKind::Connect(ok), form, "Type the access token the service made for you.");
                }
                form.clear_secrets();
                let cluster = choice.checked_sub(1).and_then(|i| ok.get(i)).map(|c| c.id.clone());
                let words = format!("{address} is connected as it is: IYAKKI installs nothing, changes nothing in it and removes nothing of it. Your token is checked against it and kept in your vault only.");
                self.connect_of = Some(ConnectAsk { address: address.clone(), token, cluster, namespace: ns });
                self.fr.ask(Act::Connect, &format!("Connect {address}?"), &words, "Connect", false);
            }
        }
    }

    /// The end of a deploy or a connect that ran on a worker: written to the audit only when it was done; a failure is said.
    fn poll(&mut self) {
        if self.running.is_some() {
            self.progress.extend(self.port.take_progress());
            let over = self.progress.len().saturating_sub(PROGRESS_LINES);
            self.progress.drain(..over);
        }
        while let Some(r) = self.port.take_finished() {
            self.running = None;
            self.progress.clear();
            match r {
                Ok(f) => {
                    self.port.audit(&f.action, &f.detail);
                    self.fr.ok(f.words);
                }
                Err(e) => self.fr.fail(e),
            }
        }
    }

    /// The card was confirmed: run what it asked about.
    fn confirmed(&mut self) {
        if let Some((service, cluster, options)) = self.deploy_of.take() {
            return self.run_deploy(&service, &cluster, &options);
        }
        if let Some(c) = self.connect_of.take() {
            return match self.port.connect_existing(&c.address, &c.token, c.cluster.as_deref(), &c.namespace) {
                Ok(words) => self.fr.ok(words),
                Err(e) => self.fr.fail(e),
            };
        }
        if let Some((instance, ws, repo)) = self.workspace_of.take() {
            return self.run_connect_workspace(&instance, &ws, &repo);
        }
        if let Some(name) = self.backup_of.take() {
            return self.run_backup(&name);
        }
        if let Some(name) = self.upgrade_of.take() {
            return self.run_upgrade(&name);
        }
        if let Some((name, delete_data)) = self.remove_of.take() {
            return self.run_remove(&name, delete_data);
        }
        let Some((name, start)) = self.asked.take() else { return };
        match self.port.set_running(&name, start) {
            Ok(()) => {
                self.port.audit(if start { "platform.start" } else { "platform.stop" }, &name);
                self.fr.ok(if start { format!("Starting {name}.") } else { format!("Stopped {name}.") });
            }
            Err(e) => self.fr.fail(e),
        }
    }

    /// Start a deploy (the card was confirmed, or the chat tool was approved); its end arrives with the next beat.
    fn run_deploy(&mut self, service: &str, cluster: &str, options: &[(String, String)]) {
        match self.port.deploy_with(service, cluster, options) {
            Ok(words) => {
                self.running = Some(words.split(':').next().unwrap_or("Deploying").to_string());
                self.progress.clear();
                self.fr.ok(words);
            }
            Err(e) => self.fr.fail(e),
        }
    }

    /// Connect a workspace (the card was confirmed, or the chat tool was approved): audited by the instance and the workspace only when it was done.
    fn run_connect_workspace(&mut self, instance: &str, ws: &str, repo: &str) {
        match self.port.connect_workspace(instance, ws, repo) {
            Ok(words) => {
                self.port.audit("platform.connect_workspace", &format!("{instance} {ws}"));
                self.fr.ok(words);
            }
            Err(e) => self.fr.fail(e),
        }
    }

    /// Back up one instance (the card was confirmed, or the chat tool was approved): audited by name only when it was done.
    fn run_backup(&mut self, name: &str) {
        match self.port.backup(name) {
            Ok(words) => {
                self.port.audit("platform.backup", name);
                self.fr.ok(words);
            }
            Err(e) => self.fr.fail(e),
        }
    }

    /// Upgrade one instance (the card was confirmed, or the chat tool was approved): audited by name only when it was done.
    fn run_upgrade(&mut self, name: &str) {
        match self.port.upgrade(name) {
            Ok(words) => {
                self.port.audit("platform.upgrade", name);
                self.fr.ok(words);
            }
            Err(e) => self.fr.fail(e),
        }
    }

    /// Remove one instance (the card was confirmed, or the chat tool was approved): audited by name only when it was done; a deletion of data says so.
    fn run_remove(&mut self, name: &str, delete_data: bool) {
        match self.port.remove(name, delete_data) {
            Ok(words) => {
                self.port.audit("platform.remove", &if delete_data { format!("{name} (data deleted)") } else { name.to_string() });
                self.fr.ok(words);
            }
            Err(e) => self.fr.fail(e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        let services = match self.port.services() {
            Ok(s) => s,
            Err(e) => return ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Warn, TextStyle::Regular),
        };
        let look = self.fr.reg(Act::Look);
        let connect = self.fr.reg(Act::Connect);
        if let Some(what) = &self.running {
            y = ink.para(c, 0.0, y, w, what, TypeRole::Body, Tone::Muted, TextStyle::Regular);
            for line in &self.progress {
                y = ink.para(c, 0.0, y, w, line, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            }
        }
        y = ink.buttons(c, 0.0, y, w, &[("Read again".to_string(), look, false), ("Connect an existing service".to_string(), connect, false)]);
        if services.is_empty() {
            return ink.para(c, 0.0, y, w, "This platform offers no service.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sink = SInk { th: ink.th, m: ink.m };
        let lines = Self::lines(&services);
        let sel = self.fr.sel.min(lines.len().saturating_sub(1));
        for (n, line) in lines.iter().enumerate() {
            let (body, menu) = (self.fr.reg(Act::Row(n)), self.fr.reg(Act::Card(n, PDo::Menu)));
            let deploy = self.fr.reg(Act::Card(n, PDo::Deploy));
            let deploy_with = self.fr.reg(Act::Card(n, PDo::DeployWith));
            let connect_ws = self.fr.reg(Act::Card(n, PDo::ConnectWorkspace));
            let (details, open, backup, ss, upgrade, remove, remove_all) = (self.fr.reg(Act::Card(n, PDo::Details)), self.fr.reg(Act::Card(n, PDo::Open)), self.fr.reg(Act::Card(n, PDo::Backup)), self.fr.reg(Act::Card(n, PDo::StartStop)), self.fr.reg(Act::Card(n, PDo::Upgrade)), self.fr.reg(Act::Card(n, PDo::Remove(false))), self.fr.reg(Act::Card(n, PDo::Remove(true))));
            let spec = match line {
                Line::Service(i) => {
                    let s = &services[*i];
                    let (mine, seen) = Self::counts(s);
                    let state = match (mine, seen) {
                        (0, 0) => "not installed".to_string(),
                        (n, 0) => format!("{n} installed"),
                        (0, _) => FOUND_UNMANAGED.to_string(),
                        (n, u) => format!("{n} installed, {u} {FOUND_UNMANAGED}"),
                    };
                    CardSpec {
                        name: s.title.clone(),
                        badges: vec![(s.kind.clone(), BadgeTone::Neutral)],
                        state,
                        tone: STone::Text,
                        switch: None,
                        body,
                        buttons: Vec::new(),
                        menu,
                        menu_items: vec![("Deploy".to_string(), deploy, false), ("Deploy with options".to_string(), deploy_with, false), ("Details".to_string(), details, false), ("Open page".to_string(), open, false)],
                        menu_open: self.menu == Some(n),
                        expanded: false,
                        focused: n == sel,
                        details: Vec::new(),
                        progress: None,
                    }
                }
                Line::Instance(i, j) => {
                    let inst = &services[*i].instances[*j];
                    CardSpec {
                        name: format!("{} on {}", inst.name, inst.cluster),
                        badges: vec![(services[*i].title.clone(), BadgeTone::Neutral)],
                        state: inst.state.clone(),
                        tone: if inst.state.starts_with("unreachable") { STone::Warn } else { STone::Muted },
                        switch: None,
                        body,
                        buttons: vec![("Start or stop".to_string(), ss, true)],
                        menu,
                        menu_items: vec![("Connect a workspace".to_string(), connect_ws, false), ("Upgrade".to_string(), upgrade, false), ("Back up".to_string(), backup, false), ("Remove".to_string(), remove, false), ("Remove and delete data".to_string(), remove_all, false), ("Open page".to_string(), open, false), ("Details".to_string(), details, false)],
                        menu_open: self.menu == Some(n),
                        expanded: false,
                        focused: n == sel,
                        details: Vec::new(),
                        progress: None,
                    }
                }
            };
            y = cards::draw(sink, c, 0.0, y, w, &spec);
        }
        y
    }
}

impl SettingsPanel for PlatformPanel {
    fn id(&self) -> &'static str {
        "platform"
    }
    fn title(&self) -> String {
        "Platform services".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    /// Services run on the clusters and keep the person's data: administrators only (the stricter choice; the old page was open to the person who may run clusters).
    fn gate(&self) -> Gate {
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "PlatformPort"
    }
    fn summary(&self) -> Option<String> {
        let s = self.port.services().ok()?;
        let installed = s.iter().filter(|x| Self::counts(x).0 > 0).count();
        let seen = s.iter().filter(|x| Self::counts(x).1 > 0).count();
        let found = if seen > 0 { format!(", {seen} found") } else { String::new() };
        Some(format!("{} service{}, {installed} installed{found}", s.len(), if s.len() == 1 { "" } else { "s" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("platform_services_status", "List the platform services (Gitea, the private store, ...) with what is installed of each, where it runs and whether it is running. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("platform_service_open", "Open the page of a running platform service instance (by its name, for example gitea-main) in the Browser. Changes nothing.", r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#, false),
            ToolSpec::new("platform_service_backup", "Back up an installed platform service instance (by its name, for example gitea-main): a copy of its data inside the cluster and one copy here. The person approves a card first. Administrators only.", r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#, true),
            ToolSpec::new("platform_service_upgrade", "Upgrade an installed platform service instance (by its name, for example gitea-main) to the newest version the platform knows; it is backed up first. The person approves a card that names both versions. Administrators only.", r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#, true),
            ToolSpec::new("platform_service_remove", "Remove an installed platform service instance (by its name, for example gitea-main). Its data is KEPT unless delete_data is true, which deletes it too and cannot be undone. The person approves a card that says which. Administrators only.", r#"{"type":"object","properties":{"name":{"type":"string"},"delete_data":{"type":"boolean"}},"required":["name"]}"#, true),
            ToolSpec::new("platform_service_deploy", "Deploy a platform service (by its id, for example gitea or store) on a cluster (by its id or name, from the clusters the page offers). It is installed with the usual options unless `options` (option keys to values, such as storage_size or namespace) says otherwise, and a value the core refuses is said back; it runs for a few minutes and the page says when it is done. The person approves a card first. Administrators only.", r#"{"type":"object","properties":{"service":{"type":"string"},"cluster":{"type":"string"},"options":{"type":"object"}},"required":["service","cluster"]}"#, true),
            ToolSpec::new("platform_service_connect_workspace", "Connect one of the person's workspaces (by its name) to an installed git service instance (by its name, for example gitea-main): a repository is made on it (named after the workspace unless `repo` says otherwise) and becomes the workspace's origin. The person approves a card that shows the core's plan first. Administrators only.", r#"{"type":"object","properties":{"name":{"type":"string"},"workspace":{"type":"string"},"repo":{"type":"string"}},"required":["name","workspace"]}"#, true),
            ToolSpec::new("platform_service_connect", "Open the form to connect a service that already runs (its address, optionally given here). The access token is typed by the person in the form and is never passed through the chat. The person sees a card before anything is connected. Administrators only.", r#"{"type":"object","properties":{"address":{"type":"string"}}}"#, false),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }

    fn deep_links(&self) -> &'static [&'static str] {
        &["platform:"]
    }

    /// The links of the Store and the AI IDE: `platform:ID` chooses the service and asks the first question of the deploy wizard (which cluster; nothing
    /// runs), `platform:ID:manage` only chooses it. A name that is not a service is said in words.
    fn open_item(&mut self, item: &str) {
        let rest = item.strip_prefix("platform:").unwrap_or("");
        let (id, manage) = match rest.strip_suffix(":manage") {
            Some(id) => (id, true),
            None => (rest, false),
        };
        let Ok(services) = self.port.services() else { return };
        let Some(at) = Self::lines(&services).iter().position(|l| matches!(l, Line::Service(i) if services[*i].id == id)) else {
            return self.fr.fail(&format!("There is no service called {id} in the list."));
        };
        self.fr.sel = at;
        if !manage {
            self.deploy_form(id, false);
        }
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "platform_services_status" => {
                let services = self.port.services()?;
                let parts: Vec<String> = services
                    .iter()
                    .map(|s| {
                        if s.instances.is_empty() {
                            format!("{} (not installed)", s.title)
                        } else {
                            let inst: Vec<String> = s.instances.iter().map(|i| format!("{} on {} ({})", i.name, i.cluster, i.state)).collect();
                            format!("{}: {}", s.title, inst.join(", "))
                        }
                    })
                    .collect();
                Ok(if parts.is_empty() { "This platform offers no service.".to_string() } else { parts.join("; ") + "." })
            }
            "platform_service_open" => {
                let a = Args::parse(args_json)?;
                let name = a.str("name").unwrap_or_default().trim().to_string();
                let services = self.port.services()?;
                let Some(inst) = services.iter().flat_map(|s| s.instances.iter()).find(|i| i.name == name) else { return Err(format!("There is no platform service instance named {name:?}.")) };
                let url = Self::page_of(inst)?;
                self.fr.request(Open::App("browser".into(), format!("newtab:{url}")));
                Ok(format!("Opening the page of {name} ({url}) in the Browser."))
            }
            "platform_service_backup" => {
                let name = Args::parse(args_json)?.str("name").unwrap_or_default().trim().to_string();
                let services = self.port.services()?;
                if !services.iter().flat_map(|s| s.instances.iter()).any(|i| i.name == name) {
                    return Err(format!("There is no platform service instance named {name:?}."));
                }
                if !self.admin() {
                    return Err("Only administrators start or stop platform services.".into());
                }
                self.run_backup(&name);
                match self.fr.status_clone() {
                    Some((true, t)) => Ok(t),
                    Some((false, t)) => Err(t),
                    None => Err("Nothing was changed.".into()),
                }
            }
            "platform_service_upgrade" => {
                let name = Args::parse(args_json)?.str("name").unwrap_or_default().trim().to_string();
                let services = self.port.services()?;
                if !services.iter().flat_map(|s| s.instances.iter()).any(|i| i.name == name) {
                    return Err(format!("There is no platform service instance named {name:?}."));
                }
                if !self.admin() {
                    return Err("Only administrators start or stop platform services.".into());
                }
                self.run_upgrade(&name);
                match self.fr.status_clone() {
                    Some((true, t)) => Ok(t),
                    Some((false, t)) => Err(t),
                    None => Err("Nothing was changed.".into()),
                }
            }
            "platform_service_remove" => {
                let a = Args::parse(args_json)?;
                let name = a.str("name").unwrap_or_default().trim().to_string();
                let delete_data = a.bool("delete_data").unwrap_or(false);
                let services = self.port.services()?;
                if !services.iter().flat_map(|s| s.instances.iter()).any(|i| i.name == name) {
                    return Err(format!("There is no platform service instance named {name:?}."));
                }
                if !self.admin() {
                    return Err("Only administrators start or stop platform services.".into());
                }
                self.run_remove(&name, delete_data);
                match self.fr.status_clone() {
                    Some((true, t)) => Ok(t),
                    Some((false, t)) => Err(t),
                    None => Err("Nothing was changed.".into()),
                }
            }
            "platform_service_deploy" => {
                let a = Args::parse(args_json)?;
                let (service, cluster) = (a.str("service").unwrap_or_default().trim().to_string(), a.str("cluster").unwrap_or_default().trim().to_string());
                if !self.admin() {
                    return Err("Only administrators start or stop platform services.".into());
                }
                if !self.port.services()?.iter().any(|s| s.id == service) {
                    return Err(format!("There is no platform service named {service:?}."));
                }
                let all = self.port.clusters()?;
                let Some(c) = all.iter().find(|c| c.id == cluster || c.name == cluster) else { return Err(format!("There is no cluster named {cluster:?}.")) };
                let options = a.strings("options");
                self.port.deploy_preview_with(&service, &c.id, &options)?;
                self.run_deploy(&service, &c.id, &options);
                match self.fr.status_clone() {
                    Some((true, t)) => Ok(t),
                    Some((false, t)) => Err(t),
                    None => Err("Nothing was changed.".into()),
                }
            }
            "platform_service_connect_workspace" => {
                let a = Args::parse(args_json)?;
                let (name, ws, repo) = (a.str("name").unwrap_or_default().trim().to_string(), a.str("workspace").unwrap_or_default().trim().to_string(), a.str("repo").unwrap_or_default().trim().to_string());
                if !self.admin() {
                    return Err("Only administrators start or stop platform services.".into());
                }
                if !self.port.services()?.iter().flat_map(|s| s.instances.iter()).any(|i| i.name == name) {
                    return Err(format!("There is no platform service instance named {name:?}."));
                }
                if !self.port.workspace_names()?.iter().any(|w| *w == ws) {
                    return Err(format!("You have no workspace named {ws:?}."));
                }
                self.port.connect_workspace_preview(&name, &ws, &repo)?;
                self.run_connect_workspace(&name, &ws, &repo);
                match self.fr.status_clone() {
                    Some((true, t)) => Ok(t),
                    Some((false, t)) => Err(t),
                    None => Err("Nothing was changed.".into()),
                }
            }
            "platform_service_connect" => {
                let address = Args::parse(args_json)?.str("address").unwrap_or_default().trim().to_string();
                if !self.admin() {
                    return Err("Only administrators start or stop platform services.".into());
                }
                self.connect_form(&address);
                if !self.fr.form_open() {
                    return Err(self.fr.status_clone().map(|s| s.1).unwrap_or_else(|| "The form could not be opened.".into()));
                }
                Ok("The form to connect a service is open: the person types the access token there (it is not passed through the chat) and sees a card before anything is connected.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return if self.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            Got::Act(a) => self.act(a),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Tick => self.poll(),
            Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.port.services().map(|s| Self::lines(&s).len()).unwrap_or(0);
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Enter => self.act(Act::Details),
                    UiKey::Char('i') => self.act(Act::Details),
                    UiKey::Char('b') => self.act(Act::StartStop),
                    UiKey::Char('k') => self.act(Act::Backup),
                    UiKey::Char('u') => self.act(Act::Upgrade),
                    UiKey::Char('x') => self.act(Act::Remove(false)),
                    UiKey::Char('X') => self.act(Act::Remove(true)),
                    UiKey::Char('o') => self.act(Act::Open),
                    UiKey::Char('d') => self.act(Act::Deploy),
                    UiKey::Char('D') => self.act(Act::DeployWith),
                    UiKey::Char('c') => self.act(Act::Connect),
                    UiKey::Char('w') => self.act(Act::ConnectWorkspace),
                    UiKey::Char('r') => self.act(Act::Look),
                    other => self.fr.scroll_key(other),
                }
            }
        }
        if !self.fr.asking() {
            // a card that was answered no leaves nothing behind, least of all a token
            self.deploy_of = None;
            self.connect_of = None;
            self.workspace_of = None;
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        let len = self.port.services().map(|s| Self::lines(&s).len()).unwrap_or(0);
        self.fr.clamp_sel(len);
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
