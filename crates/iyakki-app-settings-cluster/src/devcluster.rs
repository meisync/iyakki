//! Settings -> Clusters (the dev cluster page, `docs/K3S-DEV.md` phases 4 and 5) as a `SettingsPanel` (deep link `tab:devcluster`, alias `clusters`;
//! administrators).
//!
//! * Profiles: every cluster IYAKKI can find (this machine's k3s, the cluster IYAKKI installed, `$KUBECONFIG`, `~/.kube/config`, this pod's service account,
//!   kubeconfigs held in a vault) with server, node name, version, whether it answers and why the assistant may only read from it. Test the connection, make
//!   it the default for you or for one workspace, hide or show it (IYAKKI-side only, the file is never touched), disconnect, add a vault profile, and
//!   choose the registry (A in-cluster, B system, C existing) with the same plan-and-approve logic as the K8S panel.
//! * The machine's own cluster: with no cluster on a bare-metal machine "Set up a local cluster" shows a plan (what is downloaded and checked, where it
//!   goes, what starts, the ports) and only an approval runs it; afterwards Start, Stop, Restart, Logs, Upgrade, Autostart, Fixed address, Offline,
//!   Reset and Uninstall. With a cluster that is not IYAKKI's, or in a desktop window, the page only manages profiles and registries.
//!
//! A plan is shown on the page itself (replacing the profile list, scrollable) with Approve and Cancel; nothing runs before Approve. The slow work (the look
//! at the clusters, a connection test, a download, a plan lookup) is the port's: a panel starts a job and reads the answer on every heartbeat. Every change
//! is audited by name, never by value.
//!
//! Keys: Up and Down choose, `r` look again, `t` test, `d` my default, `w` workspace default, `k` next workspace, `h` hide or show, `x` disconnect, `v` add
//! a vault profile, `V` remove one, `g` registry; for administrators `s` set up, `b` start, `o` stop, `e` restart, `l` logs, `p` upgrade, `a` autostart,
//! `f` fixed address, `n` offline, `z` reset, `U` uninstall; on a plan `y` or Enter approve, `n` or Esc cancel. Esc leaves.
//!
//! Not here (they are their own pages of the old screen, with their own files): Platform services (`P`) and the Clusters registry (`C`), listed as
//! still on the old page in the feature matrix.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::selecttext::{SelEvent, SelectableText};
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self, CardSpec, Ink as SInk, Tone as STone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{ClusterRow, DevClusterPort, JobDone, Machine, Plan, PlanKind, RegistryChoice, RowKind, Situation};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "clusters multiple several local remote switch active k3s kubernetes cluster kubectl kubeconfig deploy registry namespace podman profile context node bare metal in-cluster service account vault developer";

const NO_ROW: &str = "No cluster is selected.";
const NO_WORKSPACE: &str = "You have no workspace yet (the AI IDE makes them).";

/// What a control of a cluster card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DDo {
    Menu,
    Test,
    DefaultMe,
    DefaultWorkspace,
    Hide,
    Disconnect,
    VaultRemove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the cluster card at this index: it acts on THAT cluster.
    Card(usize, DDo),
    Row(usize),
    Look,
    Test,
    DefaultMe,
    DefaultWorkspace,
    NextWorkspace,
    Hide,
    Disconnect,
    Vault,
    VaultRemove,
    Registry,
    Setup,
    Start,
    Stop,
    Restart,
    Logs,
    Upgrade,
    Autostart,
    FixedIp,
    Offline,
    Reset,
    Uninstall,
    /// The plan on the page: approve it, or cancel it.
    Approve,
    Cancel,
    /// The question was confirmed: remove the vault profile that was asked about.
    RemoveVaultYes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormKind {
    Setup,
    Reset,
    Uninstall,
    Vault,
    Registry,
}

/// The page that replaces the list: a plan to approve, or a log to read.
struct Sheet {
    title: String,
    text: String,
    blocked: String,
    plan: Option<Plan>,
}

pub struct DevClusterPanel {
    port: Box<dyn DevClusterPort>,
    fr: Frame<Act, FormKind>,
    rows: Vec<ClusterRow>,
    ws: usize,
    asked: bool,
    sheet: Option<Sheet>,
    /// The lines of the plan or the log on the sheet, selectable with the pointer (F-SDK-3702).
    sel: SelectableText,
    removing: Option<String>,
    /// The cluster card whose menu is open.
    menu: Option<usize>,
}

impl DevClusterPanel {
    pub fn new(port: Box<dyn DevClusterPort>) -> DevClusterPanel {
        DevClusterPanel { port, fr: Frame::new(), rows: Vec::new(), ws: 0, asked: false, sheet: None, removing: None, menu: None, sel: SelectableText::new() }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn selected(&self) -> usize {
        self.fr.sel
    }

    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }

    pub fn asking(&self) -> bool {
        self.fr.asking()
    }

    /// The title and the words of the open question.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    /// The open form.
    pub fn form(&self) -> Option<&ModalForm> {
        self.fr.form_ref()
    }

    /// The plan or the log on the page: its title and its text.
    pub fn sheet(&self) -> Option<(&str, &str)> {
        self.sheet.as_ref().map(|s| (s.title.as_str(), s.text.as_str()))
    }

    /// The workspace the choices apply to.
    pub fn workspace(&self) -> usize {
        self.ws
    }

    fn refresh(&mut self) {
        let keep = self.rows.get(self.fr.sel).map(|r| r.id.clone());
        self.rows = self.port.clusters();
        if let Some(at) = keep.and_then(|id| self.rows.iter().position(|r| r.id == id)) {
            self.fr.sel = at;
        }
        self.fr.clamp_sel(self.rows.len());
        let n = self.port.workspaces().len();
        if self.ws >= n {
            self.ws = 0;
        }
    }

    fn row(&mut self) -> Option<ClusterRow> {
        let r = self.rows.get(self.fr.sel).cloned();
        if r.is_none() {
            self.fr.fail(NO_ROW);
        }
        r
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail("Only an administrator can change this machine's cluster.");
        false
    }

    fn say(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn show(&mut self, p: Plan) {
        self.sheet = Some(Sheet { title: p.title.clone(), text: p.text.clone(), blocked: p.blocked.clone(), plan: Some(p) });
    }

    fn heartbeat(&mut self) {
        if !self.asked {
            self.asked = true;
            self.port.scan();
        }
        match self.port.poll() {
            Some(JobDone::Msg(r)) => self.say(r),
            Some(JobDone::Plan(p)) => self.show(p),
            None => {}
        }
        self.refresh();
    }

    /// A control of card `i`: the focus moves to that cluster first, then the old action runs on it.
    fn at(&mut self, i: usize, d: DDo) {
        if i >= self.rows.len() {
            return;
        }
        self.fr.sel = i;
        let was = self.menu.take();
        match d {
            DDo::Menu => self.menu = if was == Some(i) { None } else { Some(i) },
            DDo::Test => self.act(Act::Test),
            DDo::DefaultMe => self.act(Act::DefaultMe),
            DDo::DefaultWorkspace => self.act(Act::DefaultWorkspace),
            DDo::Hide => self.act(Act::Hide),
            DDo::Disconnect => self.act(Act::Disconnect),
            DDo::VaultRemove => self.act(Act::VaultRemove),
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::Card(i, d) = a {
            return self.at(i, d);
        }
        self.menu = None;
        if let Act::Row(i) = a {
            self.fr.sel = i.min(self.rows.len().saturating_sub(1));
            return;
        }
        match a {
            Act::Card(..) => {}
            Act::Look => {
                self.port.scan();
                return self.fr.ok("Looking for clusters again...");
            }
            Act::Approve => return self.approve(),
            Act::Cancel => {
                self.sheet = None;
                return;
            }
            Act::Test => return self.test(),
            Act::DefaultMe => return self.default_me(),
            Act::DefaultWorkspace => return self.default_workspace(),
            Act::NextWorkspace => {
                let names = self.port.workspaces();
                if names.is_empty() {
                    return self.fr.fail(NO_WORKSPACE);
                }
                self.ws = (self.ws + 1) % names.len();
                return self.fr.ok(format!("Workspace choices now apply to {}.", names[self.ws]));
            }
            Act::Hide => return self.hide(),
            Act::Disconnect => return self.disconnect(),
            Act::Vault => {
                let f = ModalForm::new(A_FORM, "Add a kubeconfig held in a vault")
                    .text("Profile name", "", "e.g. staging eks")
                    .text("Vault entry", "", "the entry that holds the kubeconfig text (Settings \u{2192} Vault); the secret never leaves the vault")
                    .choice("Which vault", &["my personal vault (uvault:)", "the system vault (vault:, administrators)"], 0, "");
                return self.fr.open_form(f, FormKind::Vault);
            }
            Act::VaultRemove => {
                return match self.rows.get(self.fr.sel).map(|r| r.kind.clone()) {
                    Some(RowKind::Vault(name)) => {
                        self.removing = Some(name.clone());
                        self.fr.ask(Act::RemoveVaultYes, "Remove this profile?", &format!("Remove the profile {name}?"), "Remove", true);
                    }
                    _ => self.fr.fail("Select a vault profile to remove it (cluster files are hidden with h)."),
                };
            }
            Act::RemoveVaultYes => {
                let Some(name) = self.removing.take() else { return };
                let r = self.port.vault_remove(&name);
                return self.say(r);
            }
            Act::Registry => return self.registry_form(),
            _ => {}
        }
        // the machine's own cluster: administrators only
        if !self.admin() {
            return;
        }
        let m = self.port.machine();
        match a {
            Act::Setup => self.setup_form(&m),
            Act::Start => self.action(PlanKind::Start),
            Act::Stop => self.action(PlanKind::Stop),
            Act::Restart => self.action(PlanKind::Restart),
            Act::Logs => match self.port.logs() {
                Ok(t) => {
                    let text = if t.trim().is_empty() { "The log is empty.".to_string() } else { t };
                    self.sheet = Some(Sheet { title: "The cluster's log".into(), text, blocked: String::new(), plan: None });
                }
                Err(e) => self.fr.fail(e),
            },
            Act::Upgrade => {
                let r = self.port.upgrade_plan();
                self.job_started(r, "Looking for a newer k3s release...");
            }
            Act::Autostart => {
                let r = self.port.toggle_autostart();
                self.say(r);
            }
            Act::FixedIp => {
                let r = self.port.toggle_fixed_ip();
                self.say(r);
            }
            Act::Offline => {
                let r = self.port.toggle_offline();
                self.say(r);
            }
            Act::Reset | Act::Uninstall => {
                if matches!(m.situation, Situation::Free(_)) {
                    return self.fr.fail("IYAKKI has not installed a cluster here.");
                }
                let node = self.port.node_name();
                let (reset, title) = if a == Act::Reset { (true, "Reset the dev cluster") } else { (false, "Uninstall the dev cluster") };
                let hint = if reset { "Deletes only the cluster's data folder: every object, volume and image in the cluster. The program, the kubeconfig and the log stay." } else { "Stops the cluster and deletes its folder with all its data. Nothing outside it is touched." };
                let f = ModalForm::new(A_FORM, title).text(&format!("Type {node} to confirm"), "", hint);
                self.fr.open_form(f, if reset { FormKind::Reset } else { FormKind::Uninstall });
            }
            _ => {}
        }
    }

    fn job_started(&mut self, r: Result<(), String>, said: &str) {
        match r {
            Ok(()) => self.fr.ok(said.to_string()),
            Err(e) => self.fr.fail(e),
        }
    }

    fn action(&mut self, kind: PlanKind) {
        match self.port.action_plan(&kind) {
            Ok(p) => self.show(p),
            Err(e) => self.fr.fail(e),
        }
    }

    fn approve(&mut self) {
        let Some(sheet) = self.sheet.as_ref() else { return };
        let Some(plan) = sheet.plan.clone() else {
            // a log has nothing to approve: the button says Close
            self.sheet = None;
            return;
        };
        if !sheet.blocked.is_empty() {
            let why = sheet.blocked.clone();
            return self.fr.fail(why);
        }
        let machine_plan = !matches!(plan.kind, PlanKind::Disconnect(_) | PlanKind::Registry);
        if machine_plan && !self.admin() {
            return;
        }
        self.sheet = None;
        let r = self.port.approve(&plan);
        self.say(r);
        if matches!(plan.kind, PlanKind::Disconnect(_)) {
            self.port.scan();
        }
    }

    fn test(&mut self) {
        let Some(r) = self.row() else { return };
        if r.kind == RowKind::Hidden {
            return self.fr.fail("A hidden cluster is never checked. Show it first, then test it.");
        }
        let res = self.port.test(&r.id);
        self.job_started(res, "Testing the connection...");
    }

    fn default_me(&mut self) {
        let Some(r) = self.row() else { return };
        if r.kind == RowKind::Hidden {
            return self.fr.fail("That cluster is hidden. Show it first.");
        }
        if !r.unreadable.is_empty() {
            return self.fr.fail(r.unreadable);
        }
        let res = self.port.set_default_me(&r.id, &r.context);
        self.say(res);
    }

    fn default_workspace(&mut self) {
        let Some(r) = self.row() else { return };
        if r.kind == RowKind::Hidden {
            return self.fr.fail("That cluster is hidden. Show it first.");
        }
        if self.port.workspaces().is_empty() {
            return self.fr.fail(NO_WORKSPACE);
        }
        let res = self.port.set_default_workspace(self.ws, &r.id, &r.context);
        self.say(res);
    }

    fn hide(&mut self) {
        let Some(r) = self.row() else { return };
        let res = match r.kind {
            RowKind::Hidden => self.port.show(&r.id),
            RowKind::Vault(_) => return self.fr.fail("A vault profile is removed with V, not hidden."),
            RowKind::Cluster => self.port.hide(&r.id),
        };
        self.say(res);
        self.port.scan();
    }

    fn disconnect(&mut self) {
        let Some(r) = self.row() else { return };
        match self.port.disconnect_plan(&r.id, &r.title) {
            Ok(p) => self.show(p),
            Err(e) => self.fr.fail(e),
        }
    }

    fn registry_form(&mut self) {
        let names = self.port.workspaces();
        let Some(ws) = names.get(self.ws) else { return self.fr.fail("The registry is chosen per workspace and you have none yet (the AI IDE makes them).") };
        let f = ModalForm::new(A_FORM, &format!("Registry for {ws}"))
            .choice(&format!("Where images go (now: {})", self.port.registry(self.ws).unwrap_or_default()), &["A  Registry pod inside the cluster (in-cluster)", "B  System registry (registry:2 container)", "C  An existing registry"], 0, "")
            .text("Existing registry (option C): host:port", "", "e.g. 192.168.1.68:30500; http unless the scheme below says https")
            .choice("Scheme (option C)", &["http", "https"], 0, "")
            .text("Port on this machine (option A)", "", "empty: 30500 on 127.0.0.1 (this machine only), or the next free one");
        self.fr.open_form(f, FormKind::Registry);
    }

    fn setup_form(&mut self, m: &Machine) {
        match &m.situation {
            Situation::Free(problems) if problems.is_empty() => {}
            Situation::Free(problems) => return self.fr.fail(format!("The cluster cannot be set up here: {}.", problems.join("; "))),
            Situation::Managed => return self.fr.fail("IYAKKI already manages a cluster here. Use Start, Stop, Upgrade, Reset or Uninstall."),
            Situation::Foreign(f) | Situation::Window(f) if !f.is_empty() => return self.fr.fail(format!("This machine already manages its own cluster ({}). IYAKKI never installs, starts or stops another one here.", f.join("; "))),
            _ => return self.fr.fail("In a desktop window IYAKKI never installs a cluster: install k3s yourself, or connect a remote cluster."),
        }
        let podman = self.port.has_podman();
        let engine = self.port.has_engine();
        let f = ModalForm::new(A_FORM, "Set up a local cluster (you see the plan next)")
            .choice(if podman { "How to run k3s (podman found)" } else { "How to run k3s (podman not installed)" }, &["Native k3s (recommended)", "k3s in Podman"], 0, "")
            .choice(if engine { "Registry for images" } else { "Registry for images (B needs podman or docker)" }, &["A  Registry pod inside the cluster (recommended)", "B  System registry (registry:2 container)", "None for now"], 0, "");
        self.fr.open_form(f, FormKind::Setup);
    }

    fn submit(&mut self, kind: FormKind, form: ModalForm) {
        let r: Result<String, String> = match kind {
            FormKind::Vault => {
                let system = form.choice_of(2) == 1;
                if system && !self.port.is_admin() {
                    Err("Only administrators use the system vault.".into())
                } else {
                    self.port.vault_add(&form.value(0), &form.value(1), system)
                }
            }
            FormKind::Reset | FormKind::Uninstall => {
                if !self.port.is_admin() {
                    return self.fr.fail("Only an administrator can change this machine's cluster.");
                }
                let typed = form.value(0);
                if kind == FormKind::Reset { self.port.reset(&typed) } else { self.port.uninstall(&typed) }
            }
            FormKind::Setup => {
                if !self.port.is_admin() {
                    return self.fr.fail("Only an administrator can change this machine's cluster.");
                }
                let registry = ["in-cluster", "system", "none"][form.choice_of(1).min(2)];
                match self.port.setup_plan(form.choice_of(0) == 1, registry) {
                    Ok(()) => Ok("Looking up the latest k3s release...".into()),
                    Err(e) => Err(e),
                }
            }
            FormKind::Registry => {
                let kind_name = ["in-cluster", "system", "remote"][form.choice_of(0).min(2)];
                let choice = RegistryChoice { kind: kind_name.into(), host_port: form.value(1), https: form.choice_of(2) == 1, node_port: form.value(3) };
                match self.port.registry_plan(self.ws, &choice) {
                    Ok(()) => Ok("Planning the registry...".into()),
                    Err(e) => Err(e),
                }
            }
        };
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.refuse(kind, form, &e),
        }
        self.refresh();
    }

    fn machine_card(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let m = self.port.machine();
        let admin = self.port.is_admin();
        let (title, detail, buttons): (&str, String, Vec<(&str, Act, bool)>) = match &m.situation {
            Situation::Managed => {
                let running = matches!(m.state.as_str(), "running" | "starting");
                let mut b = vec![if running { ("Stop", Act::Stop, false) } else { ("Start", Act::Start, true) }];
                b.extend([("Restart", Act::Restart, false), ("Logs", Act::Logs, false), ("Upgrade", Act::Upgrade, false), ("Autostart", Act::Autostart, false), ("Fixed address", Act::FixedIp, false), ("Offline", Act::Offline, false), ("Reset", Act::Reset, false), ("Uninstall", Act::Uninstall, false)]);
                ("Local cluster managed by IYAKKI", format!("{}, {} \u{b7} autostart {} \u{b7} {}", m.state, m.backend, if m.autostart { "on" } else { "off" }, m.line), b)
            }
            Situation::Foreign(f) | Situation::Window(f) if !f.is_empty() => ("This machine already manages its own cluster", format!("{}. IYAKKI never installs, starts or stops another one here; use the clusters below.", f.join("; ")), vec![]),
            Situation::Window(_) => ("No cluster found on this machine", "In a desktop window IYAKKI never installs a cluster. Install k3s yourself, or connect a remote one (a kubeconfig, or a vault entry with v).".into(), vec![]),
            Situation::Foreign(_) => ("Another cluster exists here", "IYAKKI will not set up a second one.".into(), vec![]),
            Situation::Free(problems) => {
                let d = if problems.is_empty() { "IYAKKI can install k3s in its own data folder. You first see exactly what is downloaded, checked and started, and approve.".to_string() } else { format!("Cannot be set up yet: {}.", problems.join("; ")) };
                ("No cluster on this machine", d, if problems.is_empty() { vec![("Set up a local cluster", Act::Setup, true)] } else { vec![] })
            }
        };
        y = ink.section(c, 0.0, y, w, title);
        y = ink.para(c, 0.0, y, w, &detail, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if admin && !buttons.is_empty() {
            let mut b: Vec<(String, u32, bool)> = Vec::new();
            for (label, act, primary) in buttons {
                let id = self.fr.reg(act);
                b.push((label.into(), id, primary));
            }
            y = ink.buttons(c, 0.0, y, w, &b);
        }
        y
    }

    fn sheet_view(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let Some(s) = self.sheet.as_ref() else { return 0.0 };
        let (title, text, blocked, plan) = (s.title.clone(), s.text.clone(), s.blocked.clone(), s.plan.is_some());
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        y = ink.section(c, 0.0, y, w, &title);
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if plan && blocked.is_empty() {
            let id = self.fr.reg(Act::Approve);
            b.push(("Approve".into(), id, true));
        }
        let id = self.fr.reg(Act::Cancel);
        b.push((if plan { "Cancel".into() } else { "Close".into() }, id, false));
        y = ink.buttons(c, 0.0, y, w, &b);
        if !blocked.is_empty() {
            y = ink.para(c, 0.0, y, w, &blocked, TypeRole::Body, Tone::Bad, TextStyle::Bold);
        }
        let size = ink.m.size(TypeRole::Small);
        for line in text.lines() {
            let tone = if line.contains("level=error") || line.contains("Failed") { Tone::Bad } else { Tone::Text };
            let shown = if line.is_empty() { " " } else { line };
            // each wrapped line is registered for the pointer before it is drawn, a wrapped line is a soft continuation of its log line
            let top = y;
            for (i, l) in iyakki_ui_sdk::chatview::wrap(c, size, TextStyle::Mono, shown, w).iter().enumerate() {
                self.sel.line(c, ink.th, (0.0, y), size, TextStyle::Mono, l, i > 0);
                c.text(0.0, y, size, ink.color(tone), l, TextStyle::Mono);
                y += ink.m.leading(size);
            }
            c.hit(Rect::new(0.0, top, w, y - top), iyakki_ui_sdk::canvas::Hit::new(0, shown.to_string(), iyakki_ui_sdk::canvas::Role::Text));
            y += ink.m.gap(Space::Xs);
        }
        y
    }

    /// Lines of the sheet registered for selecting in the last frame (a test).
    pub fn selectable_lines(&self) -> usize {
        self.sel.line_count()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        if self.sheet.is_some() {
            return self.sheet_view(c, ink, w);
        }
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(b) = self.port.busy() {
            y = ink.para(c, 0.0, y, w, &b, TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        if let Some(j) = self.port.job() {
            y = ink.para(c, 0.0, y, w, &format!("Working: {j}..."), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        y = self.machine_card(c, ink, w, y);
        y += ink.m.gap(Space::Md);
        let sink = SInk { th: ink.th, m: ink.m };
        let (vault, look) = (self.fr.reg(Act::Vault), self.fr.reg(Act::Look));
        y = ink.buttons(c, 0.0, y, w, &[("Add vault profile".to_string(), vault, false), ("Look again".to_string(), look, false)]);
        let rows = self.rows.clone();
        let sel = self.fr.sel.min(rows.len().saturating_sub(1));
        if rows.is_empty() {
            let msg = if self.port.scanning() || !self.asked { "Looking for clusters..." } else { "No kubeconfig was found (looked in $KUBECONFIG, ~/.kube/config, /etc/rancher/k3s/k3s.yaml). Add one held in a vault, or install a cluster." };
            y = ink.para(c, 0.0, y, w, msg, TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, r) in rows.iter().enumerate() {
            let bad = r.chips.iter().any(|c| c == "unreachable" || c == "production-looking");
            let good = r.chips.iter().any(|c| c == "reachable");
            let (body, menu) = (self.fr.reg(Act::Row(i)), self.fr.reg(Act::Card(i, DDo::Menu)));
            let reg = |s: &mut Self, d: DDo| s.fr.reg(Act::Card(i, d));
            let mut items = vec![("My default".to_string(), reg(self, DDo::DefaultMe), false), ("Workspace default".to_string(), reg(self, DDo::DefaultWorkspace), false), ("Hide or show".to_string(), reg(self, DDo::Hide), false), ("Disconnect".to_string(), reg(self, DDo::Disconnect), true)];
            if matches!(r.kind, RowKind::Vault(_)) {
                items.push(("Remove vault profile".to_string(), reg(self, DDo::VaultRemove), true));
            }
            let spec = CardSpec {
                name: r.title.clone(),
                badges: r.chips.iter().map(|c| (c.clone(), if c == "reachable" { BadgeTone::Ok } else if c == "unreachable" || c == "production-looking" { BadgeTone::Err } else { BadgeTone::Neutral })).collect(),
                state: r.sub.clone(),
                tone: if bad { STone::Bad } else if good { STone::Good } else { STone::Text },
                switch: None,
                body,
                buttons: vec![("Test".to_string(), reg(self, DDo::Test), true)],
                menu,
                menu_items: items,
                menu_open: self.menu == Some(i),
                expanded: false,
                focused: i == sel,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(sink, c, 0.0, y, w, &spec);
        }
        if let Some(r) = rows.get(sel) {
            y = ink.para(c, 0.0, y, w, &r.detail, TypeRole::Small, if r.detail_warn { Tone::Warn } else { Tone::Muted }, TextStyle::Regular);
        }
        let names = self.port.workspaces();
        let ns = self.port.namespace(self.ws);
        let (next, regi) = (self.fr.reg(Act::NextWorkspace), self.fr.reg(Act::Registry));
        let ws_name = names.get(self.ws).cloned().unwrap_or_else(|| "none".to_string());
        let reg_value = names.get(self.ws).and_then(|_| self.port.registry(self.ws)).unwrap_or_else(|| "none chosen".to_string());
        let g = Group::new("Where writes go", vec![
            SRow::new("Workspace", &format!("Writes go only to the namespace {ns}. Every write asks first."), Control::Choice(ws_name), next),
            SRow::new("Registry", "A cluster whose name, context or server says \u{201c}prod\u{201d} is read-only for the assistant.", Control::Choice(reg_value), regi),
        ]);
        rows::draw(sink, c, 0.0, y, w, &g)
    }
}

impl SettingsPanel for DevClusterPanel {
    fn id(&self) -> &'static str {
        "devcluster"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["clusters"]
    }
    fn title(&self) -> String {
        "Clusters".into()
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
    fn gate(&self) -> Gate {
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "DevClusterPort"
    }
    fn summary(&self) -> Option<String> {
        let rows = self.port.clusters();
        let up = rows.iter().filter(|r| r.chips.iter().any(|c| c == "reachable")).count();
        Some(format!("{} cluster{}, {up} answering", rows.len(), if rows.len() == 1 { "" } else { "s" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("cluster_status", "The state of the dev cluster IYAKKI manages here: running or not, version, node, pods, disk, autostart. Changes nothing.", none, false),
            ToolSpec::new("cluster_setup_plan", "The plan to set up a local k3s cluster (what is downloaded and checked, where it goes, what starts). Only a plan: nothing is installed.", r#"{"type":"object","properties":{"podman":{"type":"boolean"},"registry":{"type":"string"}}}"#, false),
            ToolSpec::new("cluster_offline_status", "Whether the cluster starts without a network (Offline on purpose). Changes nothing.", none, false),
            ToolSpec::new("k3s_environment", "What the machine offers k3s: podman, docker, the network, free disk. Changes nothing.", none, false),
            ToolSpec::new("cluster_start", "Start the dev cluster.", none, true),
            ToolSpec::new("cluster_stop", "Stop the dev cluster (its data stays).", none, true),
            ToolSpec::new("cluster_offline_set", "Switch Offline on purpose on or off.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: the page's tools over the port calls its keys make. A start or a stop is planned by the port and approved through it (administrators
    /// only, as the page's own approval); the Offline switch is set only when it differs. The set-up plan stays on the page. To remove: delete with `runs_tools`.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let a = iyakki_ui_sdk::toolargs::Args::parse(args_json)?;
        let yes_no = |b: bool| if b { "yes" } else { "no" };
        match tool {
            "cluster_status" => {
                let m = self.port.machine();
                Ok(format!("The dev cluster is {}, on {}. {}", m.state, m.backend, m.line))
            }
            "cluster_offline_status" => Ok(format!("Offline on purpose is {}.", if self.port.machine().offline { "on" } else { "off" })),
            "k3s_environment" => Ok(format!("Podman: {}. A container engine: {}. Backend: {}.", yes_no(self.port.has_podman()), yes_no(self.port.has_engine()), self.port.machine().backend)),
            "cluster_start" | "cluster_stop" => {
                if !self.port.is_admin() {
                    return Err("Only an administrator starts or stops the dev cluster.".into());
                }
                let kind = if tool == "cluster_start" { PlanKind::Start } else { PlanKind::Stop };
                let plan = self.port.action_plan(&kind)?;
                if !plan.blocked.is_empty() {
                    return Err(plan.blocked);
                }
                self.port.approve(&plan)
            }
            "cluster_offline_set" => {
                if !self.port.is_admin() {
                    return Err("Only an administrator switches Offline on purpose.".into());
                }
                let on = a.bool("on").ok_or("Say on: true or false.")?;
                if self.port.machine().offline == on {
                    return Ok("No change: that is how it already is.".into());
                }
                self.port.toggle_offline()
            }
            "cluster_setup_plan" => Err("The set-up plan is made on the page (Set up a local cluster): nothing is planned from here.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.heartbeat();
            return Flow::Stay;
        }
        if self.sheet.is_some() {
            match self.sel.event(ev) {
                SelEvent::Copy(t) => {
                    let n = t.chars().count();
                    self.port.copy_text(&t);
                    self.fr.ok(format!("Copied {n} characters."));
                    return Flow::Stay;
                }
                SelEvent::Changed | SelEvent::Selected { .. } => return Flow::Stay,
                SelEvent::None => {}
            }
        }
        match self.fr.route(ev) {
            Got::Leave => {
                // Esc on a plan or a log closes it; a second Esc leaves the page
                if self.sheet.take().is_some() || self.menu.take().is_some() {
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse | Got::Tick | Got::Nothing => {}
            Got::Key(k) => {
                if self.sheet.is_some() {
                    match k {
                        UiKey::Enter | UiKey::Char('y') => self.act(Act::Approve),
                        UiKey::Char('n') => self.act(Act::Cancel),
                        other => self.fr.scroll_key(other),
                    }
                    return Flow::Stay;
                }
                let len = self.rows.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Char(c) => {
                        let a = match c {
                            'r' => Act::Look,
                            't' => Act::Test,
                            'd' => Act::DefaultMe,
                            'w' => Act::DefaultWorkspace,
                            'k' => Act::NextWorkspace,
                            'h' => Act::Hide,
                            'x' => Act::Disconnect,
                            'v' => Act::Vault,
                            'V' => Act::VaultRemove,
                            'g' => Act::Registry,
                            's' => Act::Setup,
                            'b' => Act::Start,
                            'o' => Act::Stop,
                            'e' => Act::Restart,
                            'l' => Act::Logs,
                            'p' => Act::Upgrade,
                            'a' => Act::Autostart,
                            'f' => Act::FixedIp,
                            'n' => Act::Offline,
                            'z' => Act::Reset,
                            'U' => Act::Uninstall,
                            _ => return Flow::Stay,
                        };
                        self.act(a);
                    }
                    other => self.fr.scroll_key(other),
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.refresh();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| {
            self.sel.begin((area.x, area.y - v.top), &m);
            self.body(c, ink, v.w)
        });
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
