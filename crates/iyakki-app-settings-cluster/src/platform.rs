//! Settings -> Platform services as a `SettingsPanel` (deep link `tab:platform`; F-SDK-3701, second slice of the old `platform_services.rs`): the services the
//! platform can run (Gitea, the private store, ...) with what is installed of each and where it runs, a details line, and start or stop of an installed service.
//! For administrators; start and stop ask first, name the instance and are audited (`platform.start`, `platform.stop`, a refusal as `settings.denied`).
//!
//! Not on this page yet (the old page's 2503-line wizard, which needs its own port over the core's `PlatformApi`): deploying a new service (the choice of a
//! cluster, the options made from the service's schema, the exact plan, the progress), Upgrade, Remove, Connect to an existing service and
//! Connect a workspace. The page says so on its face. To remove the slice: delete this file, `platform_tests.rs`, the `PlatformPort` section of `ports.rs` and the lines of `lib.rs`.
//!
//! Keys: Up and Down choose a line (a service, or an installed instance under it), `i` or Enter the details line, `b` stop a running instance or start a stopped
//! one (asks first), `k` back up an installed instance (asks first with what will be copied; audited `platform.backup`), `o` open the instance's page in the Browser, `r` read again, Esc leaves.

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
use crate::ports::{PlatformInstance, PlatformPort, PlatformService, FOUND_UNMANAGED};
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "platform services gitea git private store registry deploy install upgrade backup remove connect workspace stop start k3s cluster";

/// What the page says it does not do yet.
const NOT_YET: &str = "Deploying a new service and its wizard are not on this page yet: use the usual Platform services screen for that, or ask in the chat.";

/// What a control of a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PDo {
    Menu,
    Details,
    Open,
    StartStop,
    Backup,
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
    fr: Frame<Act, ()>,
    /// The instance a card is about, and whether it will be started (`true`) or stopped (`false`).
    asked: Option<(String, bool)>,
    /// The instance a backup card is about.
    backup_of: Option<String>,
    /// The line whose menu is open.
    menu: Option<usize>,
}

impl PlatformPanel {
    pub fn new(port: Box<dyn PlatformPort>) -> PlatformPanel {
        PlatformPanel { port, fr: Frame::new(), asked: None, backup_of: None, menu: None }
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

    /// The card was confirmed: run what it asked about.
    fn confirmed(&mut self) {
        if let Some(name) = self.backup_of.take() {
            return self.run_backup(&name);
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

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        let services = match self.port.services() {
            Ok(s) => s,
            Err(e) => return ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Warn, TextStyle::Regular),
        };
        let look = self.fr.reg(Act::Look);
        y = ink.buttons(c, 0.0, y, w, &[("Read again".to_string(), look, false)]);
        y = ink.para(c, 0.0, y, w, NOT_YET, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if services.is_empty() {
            return ink.para(c, 0.0, y, w, "This platform offers no service.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sink = SInk { th: ink.th, m: ink.m };
        let lines = Self::lines(&services);
        let sel = self.fr.sel.min(lines.len().saturating_sub(1));
        for (n, line) in lines.iter().enumerate() {
            let (body, menu) = (self.fr.reg(Act::Row(n)), self.fr.reg(Act::Card(n, PDo::Menu)));
            let (details, open, backup, ss) = (self.fr.reg(Act::Card(n, PDo::Details)), self.fr.reg(Act::Card(n, PDo::Open)), self.fr.reg(Act::Card(n, PDo::Backup)), self.fr.reg(Act::Card(n, PDo::StartStop)));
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
                        menu_items: vec![("Details".to_string(), details, false), ("Open page".to_string(), open, false)],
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
                        menu_items: vec![("Back up".to_string(), backup, false), ("Open page".to_string(), open, false), ("Details".to_string(), details, false)],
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
        ]
    }

    fn runs_tools(&self) -> bool {
        true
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
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return if self.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            Got::Act(a) => self.act(a),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(..) | Got::Tick | Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.port.services().map(|s| Self::lines(&s).len()).unwrap_or(0);
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Enter => self.act(Act::Details),
                    UiKey::Char('i') => self.act(Act::Details),
                    UiKey::Char('b') => self.act(Act::StartStop),
                    UiKey::Char('k') => self.act(Act::Backup),
                    UiKey::Char('o') => self.act(Act::Open),
                    UiKey::Char('r') => self.act(Act::Look),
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
        let len = self.port.services().map(|s| Self::lines(&s).len()).unwrap_or(0);
        self.fr.clamp_sel(len);
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
