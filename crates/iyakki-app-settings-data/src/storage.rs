//! Settings -> Storage as a `SettingsPanel` (deep link `tab:storage`): where the accounts, settings and files are kept, how the boot drive is connected
//! (and the compatible USB mode), the drives that are open in the person's home, and the disks with what is on them. Administrators make a disk the data
//! disk (after typing its name, and `ERASE` when it holds something), make or remove virtual disks and restart. Keys: `r` rescan, `d` DISKS, `o` close drives
//! at sign-out on or off, `u` compatible USB mode, `b` restart, `n` new virtual disk, `x` delete one, `m` make the chosen disk the data disk, Up and Down choose.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::StoragePort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "disk usb drive data persistence save space format where my data is kept ram power off";

const A_FORM: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Rescan,
    Disks,
    Signout,
    Compat,
    Restart,
    NewVirtual,
    RemoveVirtual,
    UseForData,
    Pick(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    NewVirtual,
    RemoveVirtual(String),
    /// The disk, and whether it holds something (ERASE is asked too).
    Persist(String, bool),
    Restart,
}

pub struct StoragePanel {
    shell: Shell<Act>,
    modals: Modals<KindId>,
    st: State,
}

/// `Modals` wants a `Copy` kind: the kind is an index into the open question kept in the state.
type KindId = u8;

struct State {
    port: Box<dyn StoragePort>,
    sel: usize,
    status: Option<(bool, String)>,
    asked: Option<Kind>,
    /// The other app the person asked for (DISKS), handed to the host once.
    open: Option<iyakki_settings_panel::Open>,
}

impl StoragePanel {
    pub fn new(port: Box<dyn StoragePort>) -> StoragePanel {
        StoragePanel { shell: Shell::default(), modals: Modals::default(), st: State { port, sel: 0, status: None, asked: None, open: None } }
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
        self.say(false, "Only an administrator can change this.");
        false
    }

    fn open(&mut self, m: &mut Modals<KindId>, k: Kind, f: Option<ModalForm>, ask: Option<(&str, &str, &str, bool)>) {
        self.asked = Some(k);
        if let Some(f) = f {
            m.open_form(0, f);
        } else if let Some((t, msg, yes, danger)) = ask {
            m.ask(0, t, msg, yes, danger);
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<KindId>) {
        let v = self.port.view();
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Rescan => {
                self.port.rescan();
                self.say(true, "Disks rescanned.");
            }
            Act::Disks if v.disks_allowed => {
                self.port.open_disks();
                self.open = Some(iyakki_settings_panel::Open::App("disks".into(), String::new()));
            }
            Act::Signout if v.disks_allowed => {
                let on = !v.close_at_signout;
                match self.port.set_close_at_signout(on) {
                    Ok(()) => self.say(true, if on { "Your drives will be closed when you sign out." } else { "Signing out will leave your drives open (and warn you)." }),
                    Err(e) => self.say(false, format!("Could not save the choice: {e}")),
                }
            }
            Act::Compat if self.admin() => {
                let Some(u) = v.usb else { return self.say(false, "The drive IYAKKI runs from is not a USB drive (or its port could not be read), so there is nothing to change.") };
                match self.port.set_usb_compat(!u.compat) {
                    Ok(msg) => {
                        self.port.audit("storage.usbcompat", if u.compat { "off" } else { "on" });
                        self.say(true, msg);
                    }
                    Err(e) => self.say(false, format!("Could not change the USB mode: {e}")),
                }
            }
            Act::Restart if self.admin() => {
                if self.port.allows_power() {
                    self.open(m, Kind::Restart, None, Some(("Restart", "Restart this machine now?", "Restart", true)));
                } else {
                    self.say(false, "Your account may not restart the machine.");
                }
            }
            Act::NewVirtual if self.admin() && v.virtual_disks => {
                let f = ModalForm::new(A_FORM, "New virtual disk").text("Size (for example 8G, 512M)", "8G", "8G").required();
                self.open(m, Kind::NewVirtual, Some(f), None);
            }
            Act::RemoveVirtual if self.admin() && v.virtual_disks => {
                let Some(d) = v.devices.get(self.sel).cloned() else { return };
                if d.part {
                    return self.say(false, "Pick the disk itself, not one of its partitions.");
                }
                let f = ModalForm::new(A_FORM, &format!("Delete the virtual disk {} and everything on it?", d.name)).text(&format!("Type {} to confirm", d.name), "", "the image file is removed").required();
                self.open(m, Kind::RemoveVirtual(d.name), Some(f), None);
            }
            Act::UseForData if self.admin() => {
                let Some(d) = v.devices.get(self.sel).cloned() else { return };
                if let Some(why) = &d.refusal {
                    return self.say(false, format!("Cannot use it: {why}."));
                }
                let mut f = ModalForm::new(A_FORM, &format!("Erase /dev/{} and use it for IYAKKI data?", d.name)).text(&format!("Type {} to confirm", d.name), "", "everything on this disk will be lost").required();
                if let Some(w) = &d.holds {
                    f = f.text(&format!("It holds {w}. Type ERASE"), "", "ERASE").required();
                }
                self.open(m, Kind::Persist(d.name, d.holds.is_some()), Some(f), None);
            }
            _ => {}
        }
    }

    fn submit(&mut self, k: &Kind, f: &ModalForm) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator can change this.".into());
        }
        match k {
            Kind::NewVirtual => {
                let size = f.value(0).trim().to_string();
                self.port.audit("storage.virtual.new", &size);
                self.port.new_virtual_disk(&size)
            }
            Kind::RemoveVirtual(name) => {
                if f.value(0).trim() != name {
                    return Err(format!("Type {name} exactly to delete it."));
                }
                self.port.audit("storage.virtual.remove", name);
                self.port.remove_virtual_disk(name)
            }
            Kind::Persist(name, holds) => {
                if f.value(0).trim() != name {
                    return Err(format!("Type {name} exactly to erase it."));
                }
                if *holds && f.value(1).trim() != "ERASE" {
                    return Err("Type ERASE exactly: the disk holds something.".into());
                }
                self.port.audit("storage.persist", name);
                self.port.use_for_data(name)
            }
            Kind::Restart => Ok(String::new()),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let v = self.port.view();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, &v.location, TypeRole::Body, if v.saved { Tone::Good } else { Tone::Warn }, TextStyle::Bold);
        if let Some(s) = &v.space {
            y = ink.para(c, 0.0, y, w, s, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        if let Some(u) = &v.usb {
            y = ink.para(c, 0.0, y, w, &u.line, TypeRole::Small, if u.warn { Tone::Warn } else { Tone::Muted }, TextStyle::Regular);
            if !u.advice.is_empty() {
                y = ink.para(c, 0.0, y, w, &u.advice, TypeRole::Small, Tone::Warn, TextStyle::Regular);
            }
            let id = acts.reg(Act::Compat);
            let mode = if u.compat { "Compatible USB mode (no UAS) is ON: slower, steadier." } else { "Compatible USB mode (no UAS): off. Turn it on if the drive keeps disconnecting; it is slower." };
            y = ink.tap(c, 0.0, y, w, &format!("{mode} Tap or press u to switch (next start)."), Tone::Text, id, Some(u.compat));
        }
        if let Some(l) = &v.loss {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Small, Tone::Bad, TextStyle::Bold);
        }
        if v.disks_allowed {
            let sw = if v.close_at_signout { "closed at sign-out (o: leave open)" } else { "left open at sign-out (o: close them)" };
            let t = if v.open_drives.is_empty() { format!("No USB drive or card is open in your home. Drives are {sw}.") } else { format!("Open in your home: {}. Drives are {sw}.", v.open_drives.join(", ")) };
            y = ink.para(c, 0.0, y, w, &t, TypeRole::Small, Tone::Text, TextStyle::Regular);
        }
        if v.virtual_disks {
            y = ink.para(c, 0.0, y, w, "Virtual disks: this window only shows disks it makes for itself (files in its own folder), so nothing here can touch your computer's drives.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        let mut add = |l: &str, a: Act, p: bool, acts: &mut Acts<Act>| b.push((l.to_string(), acts.reg(a), p));
        add("Rescan", Act::Rescan, false, acts);
        if v.disks_allowed {
            add("Open DISKS", Act::Disks, false, acts);
            add(if v.close_at_signout { "Leave drives open at sign-out" } else { "Close drives at sign-out" }, Act::Signout, false, acts);
        }
        if self.port.is_admin() {
            add("Make data disk", Act::UseForData, false, acts);
            if v.virtual_disks {
                add("New virtual disk", Act::NewVirtual, true, acts);
                add("Delete it", Act::RemoveVirtual, false, acts);
            }
            add("Restart", Act::Restart, false, acts);
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if v.devices.is_empty() {
            let none = if v.virtual_disks { "No virtual disks yet." } else { "No disks found. Attach a USB drive or disk and rescan." };
            return ink.para(c, 0.0, y, w, none, TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, d) in v.devices.iter().enumerate() {
            let verdict = match (&d.refusal, &d.holds) {
                (Some(r), _) => r.clone(),
                (None, None) => "empty: can be used".to_string(),
                (None, Some(h)) => format!("holds {h}"),
            };
            let mut chips = vec![d.size.clone()];
            if d.removable {
                chips.push("removable".into());
            }
            if d.iyakki_data {
                chips.push("IYAKKI data".into());
            }
            if d.in_use {
                chips.push("in use".into());
            }
            let text = format!("{}: {} {} {}", d.label, d.detail, verdict, chips.join(", "));
            let id = acts.reg(Act::Pick(i));
            // a partition sits one step in from its disk (F-SDK-501)
            let step = if d.part { ink.m.gap(iyakki_ui_sdk::tokens::Space::Xl) } else { 0.0 };
            y = ink.tap(c, step, y, (w - step).max(0.0), &text, if d.in_use { Tone::Warn } else { Tone::Text }, id, Some(i == self.sel));
        }
        y
    }
}

impl SettingsPanel for StoragePanel {
    fn id(&self) -> &'static str {
        "storage"
    }
    fn title(&self) -> String {
        "Storage".into()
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
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "StoragePort"
    }
    fn summary(&self) -> Option<String> {
        Some(self.st.port.view().location)
    }
    fn take_open(&mut self) -> Option<iyakki_settings_panel::Open> {
        self.st.open.take()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: where the data is kept and the disks, as the page draws them; and the compatible USB mode set to a named state (the page's `u` key flips it:
    /// a tool says on or off, so nothing cycles), administrators only, with the page's audit line. The changes that ask (make a data disk, virtual disks,
    /// restart) stay on the page.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "storage_status" => {
                let v = self.st.port.view();
                let mut out = vec![v.location.clone()];
                out.extend(v.space.clone());
                if let Some(u) = &v.usb {
                    out.push(u.line.clone());
                    if !u.advice.is_empty() {
                        out.push(u.advice.clone());
                    }
                    out.push(format!("Compatible USB mode (no UAS): {}.", if u.compat { "on" } else { "off" }));
                }
                out.extend(v.loss.clone());
                if v.disks_allowed {
                    out.push(if v.open_drives.is_empty() { "No USB drive or card is open in your home.".to_string() } else { format!("Open in your home: {}.", v.open_drives.join(", ")) });
                }
                for d in &v.devices {
                    let verdict = match (&d.refusal, &d.holds) {
                        (Some(r), _) => r.clone(),
                        (None, None) => "empty: can be used".to_string(),
                        (None, Some(h)) => format!("holds {h}"),
                    };
                    out.push(format!("{}: {}, {}", d.label, d.size, verdict));
                }
                Ok(out.join("\n"))
            }
            "storage_usb_compat_set" => {
                let on = Args::parse(args_json)?.bool("on").ok_or("Say on: true or false.")?;
                if !self.st.port.is_admin() {
                    return Err("Only administrators can change this.".into());
                }
                let Some(u) = self.st.port.view().usb else { return Err("The drive IYAKKI runs from is not a USB drive (or its port could not be read), so there is nothing to change.".into()) };
                if u.compat == on {
                    return Ok(format!("The compatible USB mode is already {}.", if on { "on" } else { "off" }));
                }
                let said = self.st.port.set_usb_compat(on)?;
                self.st.port.audit("storage.usbcompat", if on { "on" } else { "off" });
                Ok(said)
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("storage_status", "Say where the person's data is kept, how much room is left, how the boot drive is connected and which disks could be used. Changes nothing.", none, false),
            ToolSpec::new("storage_usb_compat_set", "Switch the compatible USB mode (no UAS) for the next start. The person approves a card first.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(_, mut f) => {
                    let k = self.st.asked.clone().expect("a form is open for a kind");
                    match self.st.submit(&k, &f) {
                        Ok(m) => {
                            f.clear_secrets();
                            self.st.asked = None;
                            self.st.say(true, m);
                        }
                        Err(e) => self.modals.reopen(0, f, &e),
                    }
                }
                Out::Yes(_) => {
                    self.st.asked = None;
                    match self.st.port.restart() {
                        Ok(()) => {
                            self.st.port.audit("power.reboot", "storage");
                            self.st.say(true, "Restarting.");
                        }
                        Err(e) => self.st.say(false, e),
                    }
                }
                Out::No(_) => self.st.asked = None,
                Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Up) => self.st.sel = self.st.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.st.sel = (self.st.sel + 1).min(self.st.port.view().devices.len().saturating_sub(1)),
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    'r' => Act::Rescan,
                    'd' => Act::Disks,
                    'o' => Act::Signout,
                    'u' => Act::Compat,
                    'b' => Act::Restart,
                    'n' => Act::NewVirtual,
                    'x' => Act::RemoveVirtual,
                    'm' => Act::UseForData,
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
