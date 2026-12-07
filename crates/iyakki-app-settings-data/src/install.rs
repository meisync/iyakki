//! Settings -> Install to disk as a `SettingsPanel` (deep link `tab:install`): copy IYAKKI from the stick it is running from onto one of this computer's
//! disks. Administrators only. The page lists the disks with what is on them and why one is refused, shows the plan (nothing is written), asks a few
//! questions and erases the disk only after its drive name and its size were typed exactly. The installation runs in the port; the page reads how far it has
//! come on every beat. Keys: `i` install, `p` plan, `t` partition table (Auto, GPT, MBR), `r` look again, `b` restart, Up and Down choose, Esc leaves.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{InstallChoices, InstallPort, InstallState};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "install installer disk erase internal ssd nvme sata drive usb copy computer partition boot";

const A_FORM: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Install,
    Plan,
    Table,
    Look,
    Restart,
    Pick(usize),
    Menu(usize),
    /// "Install here" in the menu of one disk's card.
    InstallAt(usize),
}

pub struct InstallPanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn InstallPort>,
    sel: usize,
    plan: Vec<String>,
    status: Option<(bool, String)>,
    progress: Option<(String, u64, u64)>,
    /// The disk the open form erases.
    target: Option<String>,
    restart_ask: bool,
    menu: Option<usize>,
}

/// The disk a name means; the refusal lists the disks there are.
fn disk_named(st: &State, name: Option<&str>) -> Result<crate::ports::InstallDisk, String> {
    let n = name.ok_or("Say the drive name, for example nvme0n1.")?.trim().to_string();
    let disks = st.port.disks();
    if let Some(d) = disks.iter().find(|d| d.name == n) {
        return Ok(d.clone());
    }
    let names: Vec<String> = disks.iter().map(|d| d.name.clone()).collect();
    Err(format!("There is no disk called {n}. The disks are {}.", if names.is_empty() { "none".to_string() } else { names.join(", ") }))
}

impl InstallPanel {
    pub fn new(port: Box<dyn InstallPort>) -> InstallPanel {
        InstallPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, sel: 0, plan: vec![], status: None, progress: None, target: None, restart_ask: false, menu: None } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.say(false, "Only administrators can install.");
        false
    }

    fn poll(&mut self) {
        match self.port.poll() {
            InstallState::Idle => self.progress = None,
            InstallState::Running { phase, done, total } => self.progress = Some((phase, done, total)),
            InstallState::Finished(r) => {
                self.progress = None;
                match r {
                    Ok(m) => self.say(true, m),
                    Err(e) => self.say(false, e),
                }
            }
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        if let Act::Menu(i) = a {
            if i != usize::MAX {
                self.sel = i;
            }
            self.menu = if self.menu == Some(i) { None } else { Some(i) };
            return;
        }
        self.menu = None;
        let a = if let Act::InstallAt(i) = a {
            self.sel = i;
            Act::Install
        } else {
            a
        };
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Look => {
                self.port.rescan();
                self.say(true, "Disks looked at again.");
            }
            Act::Table => {
                self.port.next_table();
                self.plan.clear();
                let (l, e) = self.port.table();
                self.say(true, format!("Partition table: {l}. {e}"));
            }
            Act::Plan | Act::Install if self.admin() => {
                let disks = self.port.disks();
                let Some(d) = disks.get(self.sel).cloned() else { return self.say(false, "No disk to use.") };
                if let Err(e) = self.port.source() {
                    return self.say(false, format!("Nothing to copy from: {e}"));
                }
                let plan = match self.port.plan(&d.name) {
                    Ok(p) => p,
                    Err(e) => return self.say(false, e),
                };
                if a == Act::Plan {
                    self.plan = plan;
                    return self.say(true, "The plan is below. Nothing has been written.");
                }
                // F-SDK-9976: no words to type means the core did not answer for this disk: no form with empty words
                let Some((n, s)) = self.port.confirm_words(&d.name) else {
                    return self.say(false, format!("The core did not answer for {}, so the words that confirm the erase cannot be shown; nothing was changed. Look at the disks again.", d.path));
                };
                let (tl, _) = self.port.table();
                let f = ModalForm::new(A_FORM, &format!("Install IYAKKI on {} and ERASE it ({tl} partition table)", d.path))
                    .text("Compressed memory (zram): auto, off, 4G, 50%", "auto", "auto is recommended")
                    .text("Swap file on the disk: off or a size such as 2G", "off", "off unless you need more memory")
                    .text("Name of this computer (optional)", "", "letters, digits and -")
                    .text(&format!("Type the drive name ({n}) to erase it"), "", "everything on the disk is lost")
                    .text(&format!("Type its size ({s}) to confirm"), "", "exactly as shown");
                self.target = Some(d.name);
                m.open_form(0, f);
            }
            Act::Restart if self.admin() => {
                if self.port.allows_power() {
                    self.restart_ask = true;
                    m.ask(0, "Restart", "Restart this machine now?", "Restart", true);
                } else {
                    self.say(false, "Your account may not restart the machine.");
                }
            }
            _ => {}
        }
    }

    fn submit(&mut self, f: &ModalForm) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only administrators can install.".into());
        }
        let disk = self.target.clone().ok_or("No disk chosen.")?;
        let c = InstallChoices { zram: f.value(0).trim().to_string(), swapfile: f.value(1).trim().to_string(), hostname: f.value(2).trim().to_string() };
        let said = self.port.start(&disk, &c, f.value(3).trim(), f.value(4).trim())?;
        self.port.audit("install.disk", &format!("{disk} zram={} swapfile={}", c.zram, c.swapfile));
        self.progress = Some(("Starting".into(), 0, 1));
        Ok(said)
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "This erases the whole disk you choose and puts IYAKKI on it. Other systems on it are lost. Take a backup first.", TypeRole::Small, Tone::Warn, TextStyle::Bold);
        let (tl, te) = self.port.table();
        let (state, tone) = match self.port.source() {
            Ok(s) => (format!("Copying from {s} (the stick this system started from)"), Tone::Muted),
            Err(e) => (e, Tone::Bad),
        };
        let admin = self.port.is_admin();
        let mut items: Vec<(String, u32, bool)> = Vec::new();
        if admin {
            items.push(("Show the plan".into(), acts.reg(Act::Plan), false));
        }
        items.push((format!("Table: {tl}"), acts.reg(Act::Table), false));
        items.push(("Look again".into(), acts.reg(Act::Look), false));
        if admin {
            items.push(("Restart".into(), acts.reg(Act::Restart), true));
        }
        let mut spec = CardSpec::new("Install to disk", &state, tone).body(acts.reg(Act::Pick(usize::MAX)), true).menu(acts.reg(Act::Menu(usize::MAX)), self.menu == Some(usize::MAX), items).detail(&format!("Partition table: {tl}. {te}"));
        if admin {
            spec = spec.button("Install...", acts.reg(Act::Install), true);
        }
        if let Some((phase, done, total)) = self.progress.clone() {
            let frac = if total == 0 { 0.0 } else { done as f32 / total as f32 };
            spec.progress = Some((phase.clone(), Some(frac), format!("{phase} {}%  (do not switch the computer off)", (frac * 100.0) as u32)));
        }
        y = cards::draw(ink, c, 0.0, y, w, &spec);
        let disks = self.port.disks();
        if disks.is_empty() {
            return ink.para(c, 0.0, y, w, "No disks found. Look again.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Disks", vec![]));
        for (i, d) in disks.iter().enumerate() {
            let (state, tone) = match &d.refusal {
                Some(r) => (format!("Refused: {r}"), Tone::Muted),
                None => ("Can be used".to_string(), Tone::Good),
            };
            let items = if admin && d.refusal.is_none() { vec![("Install here...".to_string(), acts.reg(Act::InstallAt(i)), true)] } else { Vec::new() };
            let spec = CardSpec::new(&d.path, &state, tone).badge(&d.size_text).badge(if d.removable { "removable" } else { "internal" }).body(acts.reg(Act::Pick(i)), false).menu(acts.reg(Act::Menu(i)), self.menu == Some(i), items).detail(&d.detail).focused(i == self.sel);
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        if !self.plan.is_empty() {
            y = ink.section(c, 0.0, y, w, "The plan");
            for l in self.plan.clone() {
                y = ink.para(c, 0.0, y, w, &l, TypeRole::Small, Tone::Text, TextStyle::Mono);
            }
        }
        y
    }
}

impl SettingsPanel for InstallPanel {
    fn id(&self) -> &'static str {
        "install"
    }
    fn title(&self) -> String {
        "Install to disk".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        crate::GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        // administrators; a cloud tenant has no disk of its own to put the system on
        Gate { admin_only: true, hidden_in_cloud: true }
    }
    fn port(&self) -> &'static str {
        "InstallPort"
    }
    fn summary(&self) -> Option<String> {
        self.st.port.source().ok().map(|s| format!("Can install from {s}"))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        let disk = r#"{"type":"object","properties":{"disk":{"type":"string"}},"required":["disk"]}"#;
        vec![
            ToolSpec::new("install_status", "Say where IYAKKI would be copied from, the disks with the reason for each one that cannot be used, the partition table and any running install. Changes nothing.", none, false),
            ToolSpec::new("install_look", "Look at the disks again (plugged in since the page opened). Changes nothing.", none, false),
            ToolSpec::new("install_disk_plan", "Show the plan for putting IYAKKI on a disk: the table, the partitions and what is erased. Writes nothing. Administrators only.", disk, false),
            ToolSpec::new("install_table_next", "Switch the partition table choice of the install (automatic, GPT or MBR) to the next one. The person approves a card first.", none, true),
            ToolSpec::new("install_to_disk", "Put IYAKKI on a disk. Erasing a disk is confirmed on the screen (the drive name and its size are typed there), so this tool says where and erases nothing.", disk, false),
            ToolSpec::new("install_restart", "Restart this machine now, after an install (administrators only). The person approves a card first.", none, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: the readings of the page and its table switch and restart through the page's own calls. Erasing a disk is confirmed on the screen, so the
    /// erase tool refuses in words and starts nothing; a plan is for administrators and a disk that cannot be used says why.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let st = &mut self.st;
        match tool {
            "install_status" => {
                let disks: Vec<String> = st
                    .port
                    .disks()
                    .iter()
                    .map(|d| format!("{} ({}, {}, {}){}", d.name, d.path, d.detail, d.size_text, d.refusal.as_ref().map(|r| format!(", cannot be used: {r}")).unwrap_or_default()))
                    .collect();
                let (table, explain) = st.port.table();
                let source = match st.port.source() {
                    Ok(s) => format!("Copying from {s}."),
                    Err(e) => format!("Nothing to copy from: {e}."),
                };
                let running = st.progress.as_ref().map(|(phase, done, total)| format!(" Running: {phase}, {done} of {total}.")).unwrap_or_default();
                Ok(format!("{source} Disks: {}. Partition table: {table}. {explain}{running}", if disks.is_empty() { "none".to_string() } else { disks.join("; ") }))
            }
            "install_look" => {
                st.port.rescan();
                st.say(true, "Disks looked at again.");
                Ok("Disks looked at again.".into())
            }
            "install_disk_plan" => {
                if !st.port.is_admin() {
                    return Err("Only administrators can install.".into());
                }
                let disk = disk_named(st, iyakki_ui_sdk::toolargs::Args::parse(args_json)?.str("disk"))?;
                if let Some(why) = &disk.refusal {
                    return Err(format!("{} cannot be used: {why}.", disk.name));
                }
                if let Err(e) = st.port.source() {
                    return Err(format!("Nothing to copy from: {e}"));
                }
                let plan = st.port.plan(&disk.name)?;
                st.plan = plan.clone();
                st.say(true, "The plan is below. Nothing has been written.");
                Ok(plan.join("\n"))
            }
            "install_table_next" => {
                st.port.next_table();
                st.plan.clear();
                let (label, explain) = st.port.table();
                st.say(true, format!("Partition table: {label}. {explain}"));
                Ok(format!("Partition table: {label}. {explain}"))
            }
            "install_to_disk" => Err("Erasing a disk is confirmed on the screen, not in chat: open Install to disk, choose the disk and press Install, then type its drive name and its size there. Nothing is erased from chat.".into()),
            "install_restart" => {
                if !st.port.is_admin() {
                    return Err("Only administrators can install.".into());
                }
                if !st.port.allows_power() {
                    return Err("Your account may not restart the machine.".into());
                }
                st.port.restart()?;
                Ok("The machine is restarting.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.st.poll();
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(_, mut f) => match self.st.submit(&f) {
                    Ok(m) => {
                        f.clear_secrets();
                        self.st.target = None;
                        self.st.say(true, m);
                    }
                    Err(e) => self.modals.reopen(0, f, &e),
                },
                Out::Yes(_) => {
                    self.st.restart_ask = false;
                    match self.st.port.restart() {
                        Ok(()) => {
                            self.st.port.audit("power.reboot", "storage");
                            self.st.say(true, "Restarting.");
                        }
                        Err(e) => self.st.say(false, e),
                    }
                }
                Out::No(_) => {
                    self.st.restart_ask = false;
                    self.st.target = None;
                }
                Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if self.st.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Up) => self.st.sel = self.st.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.st.sel = (self.st.sel + 1).min(self.st.port.disks().len().saturating_sub(1)),
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    'i' => Act::Install,
                    'p' => Act::Plan,
                    't' => Act::Table,
                    'r' => Act::Look,
                    'b' => Act::Restart,
                    _ => return Flow::Stay,
                };
                self.st.act(a, &mut self.modals);
            }
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}
