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

use crate::draw::{Ink, Tone};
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
}

impl InstallPanel {
    pub fn new(port: Box<dyn InstallPort>) -> InstallPanel {
        InstallPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, sel: 0, plan: vec![], status: None, progress: None, target: None, restart_ask: false } }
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
                let (n, s) = self.port.confirm_words(&d.name).unwrap_or_default();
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
        match self.port.source() {
            Ok(s) => y = ink.para(c, 0.0, y, w, &format!("Copying from {s} (the stick this system started from)"), TypeRole::Small, Tone::Muted, TextStyle::Regular),
            Err(e) => y = ink.para(c, 0.0, y, w, &e, TypeRole::Small, Tone::Bad, TextStyle::Regular),
        }
        let (tl, te) = self.port.table();
        y = ink.para(c, 0.0, y, w, &format!("Partition table: {tl}. {te}"), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if let Some((phase, done, total)) = self.progress.clone() {
            let frac = if total == 0 { 0.0 } else { done as f32 / total as f32 };
            y = ink.bar(c, 0.0, y, w, frac, &format!("{phase} {}%  (do not switch the computer off)", (frac * 100.0) as u32));
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if self.port.is_admin() {
            for (l, a, p) in [("Install...", Act::Install, true), ("Show the plan", Act::Plan, false)] {
                b.push((l.into(), acts.reg(a), p));
            }
        }
        let table = format!("Table: {tl}");
        for (l, a) in [(table.as_str(), Act::Table), ("Look again", Act::Look)] {
            b.push((l.into(), acts.reg(a), false));
        }
        if self.port.is_admin() {
            b.push(("Restart".into(), acts.reg(Act::Restart), false));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        let disks = self.port.disks();
        if disks.is_empty() {
            return ink.para(c, 0.0, y, w, "No disks found. Look again.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, d) in disks.iter().enumerate() {
            let sub = d.refusal.clone().map(|r| format!("refused: {r}")).unwrap_or_else(|| "can be used".into());
            let text = format!("{}: {} {} {} {}", d.path, d.detail, d.size_text, if d.removable { "removable" } else { "internal" }, sub);
            let id = acts.reg(Act::Pick(i));
            y = ink.tap(c, 0.0, y, w, &text, if d.refusal.is_some() { Tone::Muted } else { Tone::Text }, id, Some(i == self.sel));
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
            ToolSpec::new("install_disk_plan", "Show the plan for putting IYAKKI on a disk: the table, the partitions and what is erased. Writes nothing.", disk, false),
            ToolSpec::new("install_to_disk", "Put IYAKKI on a disk. Erases it. The person approves a card and types the drive name and size on the screen.", disk, true),
            ToolSpec::new("install_shrink_plan", "Show how a Windows or Linux partition would be shrunk to make room. Writes nothing.", none, false),
            ToolSpec::new("install_shrink", "Shrink a partition to make room for IYAKKI. The person approves a card first.", none, true),
            ToolSpec::new("install_bios_plan", "Show how IYAKKI would be added next to a BIOS-booted system. Writes nothing.", none, false),
            ToolSpec::new("install_bios", "Add IYAKKI next to a BIOS-booted system. The person approves a card first.", none, true),
        ]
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
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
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
