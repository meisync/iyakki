//! Settings -> Host name as a `SettingsPanel` (deep link `tab:hostname`, F-SDK-9961): the name the computer has on the network, the name kept for the next
//! starts, and the change of it. Administrators only. A change never happens on the first tap: the form checks the name with the rules of the installer, then a
//! card says in words what will change ("Rename this computer from A to B?"), and only the yes changes it (the real port asks the core, which audits). Keys:
//! `e` change the name and use it at once, `v` keep it for the next starts only, `r` read again.
//!
//! This is the last page the classic Settings had alone (`docs/development/SETTINGS-CLASSIC-ONLY-PAGES.md`). To remove: delete this file, `hostport.rs`,
//! the `hostname` entries of `lib.rs` and of the registry groups, and the real port in the shell adapter.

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
use iyakki_settings_panel::cards::{Ink as SInk, Tone as STone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::HostNamePort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "host name hostname computer name rename name of this computer network name mdns local address prompt";

const A_FORM: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Change the name and use it at once.
    Change,
    /// Keep the name for the next starts only.
    Keep,
    Again,
}

/// The kind of the open form or card: use at once, or keep only.
const NOW: u8 = 0;
const LATER: u8 = 1;

pub struct HostNamePanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn HostNamePort>,
    status: Option<(bool, String)>,
    /// The name the open card is about.
    pending: Option<String>,
}

impl HostNamePanel {
    pub fn new(port: Box<dyn HostNamePort>) -> HostNamePanel {
        HostNamePanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, pending: None } }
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

    /// The name is for administrators, not for a window on someone's computer and not when a boot option fixes it.
    fn machine(&mut self) -> bool {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Host name");
            self.say(false, "Only administrators can change this.");
            return false;
        }
        if !self.port.writable() {
            self.say(false, "This window shows the name of the computer it runs on and changes nothing there. The host name is changed on the IYAKKI system itself.");
            return false;
        }
        if let Some(n) = self.port.locked_by() {
            self.say(false, format!("The name is fixed by the boot option iyakki.hostname={n}. Edit the boot entry to change it."));
            return false;
        }
        true
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        match a {
            Act::Again => self.say(true, "Read again."),
            Act::Change | Act::Keep => {
                if !self.machine() {
                    return;
                }
                let kind = if a == Act::Change { NOW } else { LATER };
                m.open_form(kind, ModalForm::new(A_FORM, "Host name").text(&self.port.hint(), &self.port.now(), "for example kitchen-mac"));
            }
        }
    }

    /// The form was saved: the name is checked, then the card says what will change. Nothing is changed here.
    fn submit(&mut self, kind: u8, f: &ModalForm, m: &mut Modals<u8>) -> Result<(), String> {
        if !self.port.is_admin() {
            return Err("Only administrators can change this.".into());
        }
        let name = self.port.check(&f.value(0))?;
        let now = self.port.now();
        let (title, text, yes) = if kind == NOW {
            ("Rename this computer?", format!("Rename this computer from {now} to {name}? It is used at once on the network and in a terminal prompt, and kept for the next starts. Programs already running may keep the old name until they are restarted."), "Rename now")
        } else {
            ("Keep this name?", format!("Keep {name} as the name from the next start? The computer is still called {now} until then."), "Keep it")
        };
        self.pending = Some(name);
        m.ask(kind, title, &text, yes, false);
        Ok(())
    }

    /// The yes of the card: the name is kept, and used now when it was asked for; audited as the classic page did.
    fn rename(&mut self, name: &str, now: bool) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only administrators can change this.".into());
        }
        let name = self.port.check(name)?;
        if let Some(n) = self.port.locked_by() {
            return Err(format!("The name is fixed by the boot option iyakki.hostname={n}. Edit the boot entry to change it."));
        }
        let saved = self.port.save(&name);
        let applied = if now { Some(self.port.apply(&name)) } else { None };
        self.port.audit(if now { "hostname.apply" } else { "hostname.save" }, &name);
        match (saved, applied) {
            (Err(e), _) => Err(format!("Could not save: {e}")),
            (Ok(()), Some(Err(e))) => Err(format!("Saved for the next boots, but not applied now: {e}")),
            (Ok(()), Some(Ok(()))) => Ok(format!("The host name is now {name}, and it is kept for the next boots.")),
            (Ok(()), None) => Ok(format!("Saved: {name} is used from the next boot.")),
        }
    }

    fn describe(&self) -> String {
        let now = self.port.now();
        let mut s = format!("The computer is called {now}.");
        match self.port.kept() {
            Some(n) if n != now => s += &format!(" Kept for the next starts: {n}."),
            Some(_) => s += " It is kept for the next starts.",
            None => s += " No name is kept for the next starts (the installer's name or the default is used).",
        }
        if let Some(n) = self.port.locked_by() {
            s += &format!(" The boot option iyakki.hostname={n} fixes the name: it cannot be changed here.");
        }
        s
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let sink = SInk { th: ink.th, m: ink.m };
        if !self.port.writable() {
            y = ink.para(c, 0.0, y, w, "A desktop window shows the name of the computer it runs on, read-only. The host name is changed on the IYAKKI system itself.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let kept = self.port.kept();
        let mut rows = vec![
            SRow::new("Host name now", &self.port.hint(), Control::Choice(self.port.now()), acts.reg(Act::Change)),
            SRow::new("Kept for next boots", "How this computer shows up on your network and in a terminal prompt.", Control::Choice(kept.unwrap_or_else(|| "not set (the image's own name)".to_string())), acts.reg(Act::Keep)),
        ];
        if let Some(n) = self.port.locked_by() {
            rows.push(SRow::new("Locked", &format!("by the boot option iyakki.hostname={n}"), Control::Value(String::new()), 0).tone(STone::Warn));
        }
        rows.push(SRow::new("Read again", "", Control::Chevron, acts.reg(Act::Again)));
        rows::draw(sink, c, 0.0, y, w, &Group::new("Host name", rows))
    }
}

impl SettingsPanel for HostNamePanel {
    fn id(&self) -> &'static str {
        "hostname"
    }
    fn title(&self) -> String {
        "Host name".into()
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
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "HostNamePort"
    }
    fn summary(&self) -> Option<String> {
        Some(format!("Computer name: {}", self.st.port.now()))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("host_name_status", "Say the host name of this computer now, the name kept for the next starts and whether a boot option fixes it. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("host_name_set", "Change the host name of this computer (kept for the next starts and used at once; administrators; the person approves a card first).", r#"{"type":"object","required":["name"],"properties":{"name":{"type":"string","description":"Lower-case letters a-z, digits and '-', up to 63 characters."}}}"#, true),
        ]
    }

    /// F-SDK-2900: this page runs its two tools. To remove: delete this method and `run_tool`; the host then does not offer them.
    fn runs_tools(&self) -> bool {
        true
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "host_name_status" => Ok(self.st.describe()),
            "host_name_set" => {
                let a = Args::parse(args_json)?;
                let name = a.str("name").ok_or("say `name`, the new host name")?.to_string();
                // the host has shown the card (the tool asks every time); the same checks and audit line as the page's yes
                if !self.st.machine() {
                    return Err(self.st.status.take().map(|(_, t)| t).unwrap_or_default());
                }
                self.st.rename(&name, true)
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, f) => {
                    if let Err(e) = self.st.submit(k, &f, &mut self.modals) {
                        self.modals.reopen(k, f, &e);
                    }
                }
                Out::Yes(k) => {
                    let name = self.st.pending.take().unwrap_or_default();
                    match self.st.rename(&name, k == NOW) {
                        Ok(m) => self.st.say(true, m),
                        Err(e) => self.st.say(false, e),
                    }
                }
                Out::No(_) => self.st.pending = None,
                Out::Picked(..) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('e')) => self.st.act(Act::Change, &mut self.modals),
            UiEvent::Key(UiKey::Char('v')) => self.st.act(Act::Keep, &mut self.modals),
            UiEvent::Key(UiKey::Char('r')) => self.st.act(Act::Again, &mut self.modals),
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
