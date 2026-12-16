//! Settings -> Cluster registry as a `SettingsPanel` (deep link `tab:registry`; F-SDK-3701, first slice of the old `clusters_panel.rs`): the list of every cluster the
//! account can work against with its kind, status and the active mark, and the changes a person makes to the list: make one active (everyone may switch among the
//! clusters they see), start a local one with the computer, remove a local one (keeping its data, or deleting it on a second, dangerous card) and forget a remote
//! profile. Changes other than switching are for administrators; each is audited by name (`settings.clusters`, a refusal as `settings.denied`).
//!
//! F-SDK-9201 adds the other actions of the old page: rename, start and stop of a local cluster (asks first; start names the cost), the connection test of a remote
//! one (begun on a worker, read by polling at each heartbeat), adding a remote cluster (a name and a kubeconfig path with the chooser, or a vault entry) and a local
//! one (with the cost warning), visibility to users, Advanced (the local maximum), the detail line (version, nodes ready, last error) and the GPU badge.
//! Not done here: the download and set-up of a new local cluster's program (a later step on the real machine). To remove the slice: delete this file, `registry_tests.rs`, the `RegistryPort` section of `ports.rs` and the lines of `lib.rs`.
//!
//! Keys: Up and Down choose a row, Enter or `a` make it active, `s` autostart on or off (a local cluster), `x` remove a local cluster (keeps its data) or forget a
//! remote one, `D` remove a local cluster and delete its data, `r` read again, Esc leaves. F-SDK-9201 keys: `n` rename, `b` start or stop a local cluster, `t` test the
//! connection, `R` add a remote cluster, `L` add a local one, `v` show or hide for users, `A` Advanced on or off, `i` the detail line.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self, CardSpec, Ink as SInk, Tone as STone};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::kit::{Frame, Got};
use crate::ports::{RegistryPort, RegistryRow};
use crate::kit::A_FORM;
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "cluster clusters registry kubeconfig active switch local remote autostart remove forget profile k3s kubernetes this machine rename start stop test connection add gpu visible advanced detail";

/// What a control of a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardDo {
    Menu,
    Do(Act2),
}

/// The old actions a card's controls run on their own cluster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act2 {
    Active,
    Autostart,
    Rename,
    StartStop,
    Test,
    Visible,
    Detail,
    Remove,
    RemoveDelete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the card at this index: it acts on THAT cluster.
    Card(usize, CardDo),
    Row(usize),
    Active,
    Autostart,
    /// Remove a local cluster keeping its data, or forget a remote one (asks first).
    Remove,
    /// Remove a local cluster and delete its data (asks first, dangerous).
    RemoveDelete,
    Look,
    /// F-SDK-9201: rename (a form).
    Rename,
    /// F-SDK-9201: start a stopped local cluster or stop a running one (asks first).
    StartStop,
    /// F-SDK-9201: the connection test of a remote cluster.
    Test,
    /// F-SDK-9201: add a remote cluster (a form).
    AddRemote,
    /// F-SDK-9201: add a local cluster (a form, then a card with the cost).
    AddLocal,
    /// F-SDK-9201: show or hide the cluster for people who are not administrators.
    Visible,
    /// F-SDK-9201: Advanced, the higher maximum of local clusters.
    Advanced,
    /// F-SDK-9201: the detail line of the cluster.
    Detail,
}

/// What the open form is for (F-SDK-9201).
#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    Rename(String),
    AddRemote,
    AddLocal,
}

/// What an open card, once confirmed, runs (the id is kept so the answer acts on the row that was asked about even if the list moved).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    Remove(String, bool),
    Start(String),
    Stop(String),
    AddLocal(String),
}

/// The cost of a local cluster, said before one is added or started (the words of the old page).
const COST: &str = "A local cluster uses memory and processor time on this computer while it runs.";

pub struct RegistryPanel {
    /// The cluster whose menu is open (by id).
    menu: Option<String>,
    port: Box<dyn RegistryPort>,
    fr: Frame<Act, FormKind>,
    asked: Option<Pending>,
    /// The cluster whose connection test runs (read by polling at each heartbeat) and its name for the answer.
    testing: Option<(String, String)>,
    /// Advanced is on (the higher maximum of local clusters).
    advanced: bool,
}

impl RegistryPanel {
    pub fn new(port: Box<dyn RegistryPort>) -> RegistryPanel {
        RegistryPanel { menu: None, port, fr: Frame::new(), asked: None, testing: None, advanced: false }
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
    /// Whether a form (rename, add) is open.
    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }
    /// The title and the words of the open card.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    fn rows(&self) -> Result<Vec<RegistryRow>, String> {
        self.port.rows()
    }

    fn chosen(&self) -> Option<RegistryRow> {
        self.rows().ok()?.get(self.fr.sel).cloned()
    }

    /// A change other than switching is for administrators; the refusal is audited.
    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.port.audit("settings.denied", "Cluster registry");
        self.fr.fail("Only administrators change the cluster registry. You can still switch the active cluster.");
        false
    }

    fn make_active(&mut self, r: &RegistryRow) -> Result<String, String> {
        self.port.set_active(&r.id)?;
        self.port.audit("settings.clusters", &format!("active={}", r.id));
        Ok(format!("{} is the active cluster.", r.name))
    }

    /// A control of card `i`: the focus moves to that cluster first, then the old action runs on it.
    fn at(&mut self, i: usize, d: CardDo) {
        let Ok(rows) = self.rows() else { return };
        let Some(r) = rows.get(i) else { return };
        let id = r.id.clone();
        self.fr.sel = i;
        let was_menu = self.menu.take();
        match d {
            CardDo::Menu => self.menu = if was_menu.as_deref() == Some(id.as_str()) { None } else { Some(id) },
            CardDo::Do(a) => self.act(match a {
                Act2::Active => Act::Active,
                Act2::Autostart => Act::Autostart,
                Act2::Rename => Act::Rename,
                Act2::StartStop => Act::StartStop,
                Act2::Test => Act::Test,
                Act2::Visible => Act::Visible,
                Act2::Detail => Act::Detail,
                Act2::Remove => Act::Remove,
                Act2::RemoveDelete => Act::RemoveDelete,
            }),
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::Card(i, d) = a {
            return self.at(i, d);
        }
        self.menu = None;
        match a {
            Act::Card(..) => {}
            Act::Row(i) => self.fr.sel = i,
            Act::Look => self.fr.ok("Read the registry again."),
            Act::Active => {
                let Some(r) = self.chosen() else { return };
                match self.make_active(&r) {
                    Ok(t) => self.fr.ok(t),
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Autostart => {
                let Some(r) = self.chosen() else { return };
                if !self.admin() {
                    return;
                }
                if !r.local {
                    return self.fr.fail("A remote cluster starts by itself when the computer that hosts it does; autostart is for a local cluster.");
                }
                let on = !r.autostart;
                match self.port.set_autostart(&r.id, on) {
                    Ok(()) => {
                        self.port.audit("settings.clusters", &format!("autostart {}={}", r.id, if on { "on" } else { "off" }));
                        self.fr.ok(format!("{} {}.", r.name, if on { "starts with the computer" } else { "no longer starts with the computer" }));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Rename => {
                let Some(r) = self.chosen() else { return };
                if !self.admin() {
                    return;
                }
                self.fr.open_form(ModalForm::new(A_FORM, "Rename the cluster").text("New name", "", &format!("now {}; the id and the data stay the same", r.name)), FormKind::Rename(r.id));
            }
            Act::AddRemote => {
                if !self.admin() {
                    return;
                }
                self.fr.open_form(ModalForm::new(A_FORM, "Add a remote cluster").text("Name", "", "letters, digits, spaces and - _ . (for example gpu-box)").path("Kubeconfig file or vault entry", "", "a path, or a vault entry such as uvault:gpu-kubeconfig"), FormKind::AddRemote);
            }
            Act::AddLocal => {
                if !self.admin() {
                    return;
                }
                self.fr.open_form(ModalForm::new(A_FORM, "Add a local cluster").text("Name", "", COST), FormKind::AddLocal);
            }
            Act::StartStop => {
                let Some(r) = self.chosen() else { return };
                if !self.admin() {
                    return;
                }
                if !r.local {
                    return self.fr.fail("A remote cluster is not started or stopped here: only a local cluster is.");
                }
                if r.status.starts_with("running") {
                    self.asked = Some(Pending::Stop(r.id.clone()));
                    self.fr.ask(a, &format!("Stop {}?", r.name), "The cluster stops; its data stays and you can start it again.", "Stop", false);
                } else {
                    self.asked = Some(Pending::Start(r.id.clone()));
                    self.fr.ask(a, &format!("Start {}?", r.name), COST, "Start", false);
                }
            }
            Act::Test => {
                let Some(r) = self.chosen() else { return };
                if !r.local && r.kind != "this machine" {
                    match self.port.test_start(&r.id) {
                        Ok(()) => {
                            self.testing = Some((r.id.clone(), r.name.clone()));
                            self.fr.ok(format!("Testing {} ...", r.name));
                        }
                        Err(e) => self.fr.fail(e),
                    }
                } else {
                    self.fr.ok(format!("{} is on this machine: its status is read from its own supervisor.", r.name));
                }
            }
            Act::Visible => {
                let Some(r) = self.chosen() else { return };
                if !self.admin() {
                    return;
                }
                // KI-22001: the built-in cluster (the row of kind "this machine") is always visible to users; the registry keeps it so, so the page says that
                // instead of claiming it is hidden
                if r.kind == "this machine" {
                    self.fr.ok(format!("{} is always visible to users.", r.name));
                    return;
                }
                let on = !r.visible;
                match self.port.set_visible(&r.id, on) {
                    Ok(()) => {
                        self.port.audit("settings.clusters", &format!("visible {}={}", r.id, if on { "on" } else { "off" }));
                        self.fr.ok(format!("{} is {} to users.", r.name, if on { "visible" } else { "hidden" }));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Advanced => {
                if !self.admin() {
                    return;
                }
                let on = !self.advanced;
                match self.port.set_advanced(on) {
                    Ok(()) => {
                        self.advanced = on;
                        self.port.audit("settings.clusters", &format!("advanced={}", if on { "on" } else { "off" }));
                        self.fr.ok(if on { format!("Advanced: more local clusters are allowed. {COST}") } else { "Advanced is off: the usual number of local clusters.".to_string() });
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Detail => {
                let Some(r) = self.chosen() else { return };
                match self.port.detail(&r.id) {
                    Ok(t) => self.fr.ok(format!("{}: {t}", r.name)),
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Remove | Act::RemoveDelete => {
                let Some(r) = self.chosen() else { return };
                if !self.admin() {
                    return;
                }
                if r.kind == "this machine" {
                    return self.fr.fail("This machine cannot be removed: it is the computer you are using.");
                }
                let delete = a == Act::RemoveDelete;
                if !r.local && delete {
                    return self.fr.fail("A remote cluster has no data of ours to delete; use x to forget the profile.");
                }
                self.asked = Some(Pending::Remove(r.id.clone(), delete));
                if r.local && delete {
                    self.fr.ask(a, &format!("Remove {}?", r.name), "This deletes its data. It cannot be undone.", "Remove and delete data", true);
                } else if r.local {
                    self.fr.ask(a, &format!("Remove {}?", r.name), "The cluster is stopped and removed from the list; it keeps its data, so you can set it up again.", "Remove", false);
                } else {
                    self.fr.ask(a, &format!("Forget {}?", r.name), "This only forgets the profile on this computer. The cluster and any vault entry stay.", "Forget", false);
                }
            }
        }
    }

    /// A saved form is not yet a change for the local cluster (a card with the cost comes first); the others run at once. Empty values keep the form open.
    fn submit(&mut self, kind: FormKind, form: ModalForm) {
        let v = |i: usize| form.value(i).trim().to_string();
        match kind.clone() {
            FormKind::Rename(id) => {
                if v(0).is_empty() {
                    return self.fr.refuse(kind, form, "Give the new name.");
                }
                match self.port.rename(&id, &v(0)) {
                    Ok(()) => {
                        self.port.audit("settings.clusters", &format!("rename={id}"));
                        self.fr.ok(format!("Renamed to {}.", v(0)));
                    }
                    Err(e) => self.fr.refuse(kind, form, &e),
                }
            }
            FormKind::AddRemote => {
                if v(0).is_empty() || v(1).is_empty() {
                    return self.fr.refuse(kind, form, "Give the cluster a name and say where its kubeconfig is.");
                }
                match self.port.add_remote(&v(0), &v(1)) {
                    Ok(()) => {
                        self.port.audit("settings.clusters", &format!("add remote={}", v(0)));
                        self.fr.ok(format!("Added {}. Press t to test the connection.", v(0)));
                    }
                    Err(e) => self.fr.refuse(kind, form, &e),
                }
            }
            FormKind::AddLocal => {
                if v(0).is_empty() {
                    return self.fr.refuse(kind, form, "Give the cluster a name.");
                }
                self.asked = Some(Pending::AddLocal(v(0)));
                self.fr.ask(Act::AddLocal, &format!("Add the local cluster {}?", v(0)), COST, "Add", false);
            }
        }
    }

    /// At each heartbeat: read the answer of the connection test that was begun (the test runs on the port's worker).
    fn poll(&mut self) {
        let Some((id, name)) = self.testing.clone() else { return };
        match self.port.test_result(&id) {
            None => {}
            Some(Ok(t)) => {
                self.testing = None;
                self.fr.ok(format!("{name}: {t}"));
            }
            Some(Err(e)) => {
                self.testing = None;
                self.fr.fail(format!("{name}: {e}"));
            }
        }
    }

    /// The card was confirmed: run what it asked about.
    fn confirmed(&mut self) {
        let (id, delete) = match self.asked.take() {
            Some(Pending::Remove(id, d)) => (id, d),
            Some(Pending::AddLocal(name)) => {
                return match self.port.add_local(&name) {
                    Ok(()) => {
                        self.port.audit("settings.clusters", &format!("add local={name}"));
                        self.fr.ok(format!("Added {name} (not set up yet). {COST}"));
                    }
                    Err(e) => self.fr.fail(e),
                };
            }
            Some(p @ (Pending::Start(_) | Pending::Stop(_))) => {
                let (id, on) = match p {
                    Pending::Start(id) => (id, true),
                    Pending::Stop(id) => (id, false),
                    _ => return,
                };
                let name = self.rows().ok().and_then(|v| v.into_iter().find(|r| r.id == id)).map(|r| r.name).unwrap_or_else(|| id.clone());
                return match self.port.set_running(&id, on) {
                    Ok(()) => {
                        self.port.audit("settings.clusters", &format!("{}={id}", if on { "start" } else { "stop" }));
                        self.fr.ok(if on { format!("Starting {name}.") } else { format!("Stopped {name}.") });
                    }
                    Err(e) => self.fr.fail(e),
                };
            }
            None => return,
        };
        let Some(r) = self.rows().ok().and_then(|v| v.into_iter().find(|r| r.id == id)) else { return self.fr.fail("That cluster is gone already.") };
        let (result, detail) = if r.local { (self.port.remove_local(&id, delete), format!("remove={id}{}", if delete { " with data" } else { "" })) } else { (self.port.forget_remote(&id), format!("forget={id}")) };
        match result {
            Ok(()) => {
                self.port.audit("settings.clusters", &detail);
                self.fr.ok(format!("{} {}.", r.name, if r.local { "was removed" } else { "was forgotten" }));
            }
            Err(e) => self.fr.fail(e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        let rows = match self.rows() {
            Ok(r) => r,
            Err(e) => return ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Warn, TextStyle::Regular),
        };
        let items: Vec<(String, u32, bool)> = [("Add remote cluster", Act::AddRemote, true), ("Add local cluster", Act::AddLocal, false), ("Advanced", Act::Advanced, false), ("Read again", Act::Look, false)]
            .into_iter()
            .map(|(l, a, p)| (l.to_string(), self.fr.reg(a), p))
            .collect();
        y = ink.buttons(c, 0.0, y, w, &items);
        if rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No cluster is registered.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sink = SInk { th: ink.th, m: ink.m };
        let sel = self.fr.sel.min(rows.len() - 1);
        for (i, r) in rows.iter().enumerate() {
            let reg = |s: &mut Self, d: Act2| s.fr.reg(Act::Card(i, CardDo::Do(d)));
            let (body, menu) = (self.fr.reg(Act::Row(i)), self.fr.reg(Act::Card(i, CardDo::Menu)));
            let mut badges = vec![(r.kind.clone(), BadgeTone::Neutral)];
            if r.active {
                badges.push(("active".to_string(), BadgeTone::Accent));
            }
            if let Some(g) = &r.gpu {
                badges.push((format!("GPU {g}"), BadgeTone::Neutral));
            }
            if !r.visible {
                badges.push(("hidden from users".to_string(), BadgeTone::Warn));
            }
            let unreachable = r.status.starts_with("unreachable");
            let mut state = format!("{} \u{b7} {}", r.kind, r.status);
            if r.local && r.autostart {
                state.push_str(" \u{b7} starts with the computer");
            }
            let mut buttons = Vec::new();
            if !r.active {
                buttons.push(("Make active".to_string(), reg(self, Act2::Active), true));
            }
            let mut items = vec![("Rename".to_string(), reg(self, Act2::Rename), false)];
            if r.local {
                items.push(("Start or stop".to_string(), reg(self, Act2::StartStop), false));
            } else {
                items.push(("Test connection".to_string(), reg(self, Act2::Test), false));
            }
            items.push((if r.visible { "Hide from users" } else { "Show to users" }.to_string(), reg(self, Act2::Visible), false));
            items.push(("Details".to_string(), reg(self, Act2::Detail), false));
            items.push((if r.local { "Remove (keep the data)" } else { "Remove" }.to_string(), reg(self, Act2::Remove), true));
            if r.local {
                items.push(("Remove and delete data".to_string(), reg(self, Act2::RemoveDelete), true));
            }
            let spec = CardSpec {
                name: r.name.clone(),
                badges,
                state,
                tone: if unreachable { STone::Warn } else { STone::Text },
                switch: if r.local { Some((r.autostart, reg(self, Act2::Autostart))) } else { None },
                body,
                buttons,
                menu,
                menu_items: items,
                menu_open: self.menu.as_deref() == Some(r.id.as_str()),
                expanded: false,
                focused: i == sel,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(sink, c, 0.0, y, w, &spec);
        }
        y
    }
}

impl SettingsPanel for RegistryPanel {
    fn id(&self) -> &'static str {
        "registry"
    }
    fn title(&self) -> String {
        "Cluster registry".into()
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
    /// Users switch among the clusters they see, so the page is not for administrators only; the changes inside it are.
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "RegistryPort"
    }
    fn summary(&self) -> Option<String> {
        let rows = self.port.rows().ok()?;
        let active = rows.iter().find(|r| r.active).map(|r| r.name.clone()).unwrap_or_else(|| "none".into());
        Some(format!("{} cluster{}, active: {active}", rows.len(), if rows.len() == 1 { "" } else { "s" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("clusters_registry_status", "List the clusters of the registry with their kind, status and which one is active. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("clusters_registry_set_active", "Make a cluster of the registry the active one (by its name).", r#"{"type":"object","properties":{"cluster":{"type":"string"}},"required":["cluster"]}"#, true),
        ]
    }

    /// F-SDK-3701 slice: the page's two tools run here with the keys' own checks and audit.
    fn runs_tools(&self) -> bool {
        true
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "clusters_registry_status" => {
                let rows = self.rows()?;
                let parts: Vec<String> = rows.iter().map(|r| format!("{}{} ({}, {})", r.name, if r.active { " (active)" } else { "" }, r.kind, r.status)).collect();
                Ok(if parts.is_empty() { "No cluster is registered.".to_string() } else { parts.join("; ") + "." })
            }
            "clusters_registry_set_active" => {
                let a = Args::parse(args_json)?;
                let Some(name) = a.str("cluster") else { return Err("Say which cluster by its name.".into()) };
                let rows = self.rows()?;
                let Some(r) = rows.iter().find(|r| r.name.eq_ignore_ascii_case(name.trim())).cloned() else { return Err(format!("No cluster is named {name}.")) };
                self.make_active(&r)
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
                let len = self.rows().map(|r| r.len()).unwrap_or(0);
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Enter => self.act(Act::Active),
                    UiKey::Char(c) => {
                        let a = match c {
                            'a' => Act::Active,
                            's' => Act::Autostart,
                            'x' => Act::Remove,
                            'D' => Act::RemoveDelete,
                            'r' => Act::Look,
                            'n' => Act::Rename,
                            'b' => Act::StartStop,
                            't' => Act::Test,
                            'R' => Act::AddRemote,
                            'L' => Act::AddLocal,
                            'v' => Act::Visible,
                            'A' => Act::Advanced,
                            'i' => Act::Detail,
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
        let len = self.rows().map(|r| r.len()).unwrap_or(0);
        self.fr.clamp_sel(len);
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
