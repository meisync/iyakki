//! Settings -> This computer as a `SettingsPanel` (deep link `tab:computer`, aliases `thiscomputer`, `computers`): one install can start on several
//! computers, and the settings that belong to a COMPUTER (sound, display, keyboard and pointer, microphone, GPU, power) are kept apart from the person's.
//! The page names this computer, lists the others the install has seen, lets an administrator choose per kind whether it stays per computer or is shared
//! by all, copy another computer's settings here, reset this computer's settings or forget another computer; and it shows and changes the firmware's
//! startup disk. The changes that replace settings or write the firmware ask first. Everything is audited as `settings.computer` (`settings.computer.sharing`
//! for the switches). Keys: `s d k m g p` the six kinds, `c` copy, `r` reset, `f` forget, `e` own boot entry, `b` first, `n` next restart, `v` old order,
//! `w` restart into IYAKKI.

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
use crate::ports::{ComputerPort, StartupAct};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "this computer machine hardware profile per computer shared sound display keyboard microphone gpu power copy reset forget startup disk boot order firmware efi dual boot restart into iyakki";

const A_FORM: u32 = 2000;
const SHARE_KEYS: [char; 6] = ['s', 'd', 'k', 'm', 'g', 'p'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Share(usize),
    Copy,
    Reset,
    Forget,
    Start(StartupAct),
    RebootInto,
}

/// What a question is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pend {
    Copy(String),
    Reset,
    Forget(String),
    Start(StartupAct),
}

pub struct ComputerPanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn ComputerPort>,
    status: Option<(bool, String)>,
    pend: Option<Pend>,
    /// The ids of the choices of the open list of computers.
    choices: Vec<(String, String)>,
    /// The last startup result in words: the boot order before and after, or what "restart into IYAKKI" now does.
    order_note: Option<String>,
}

/// "Before: A, then B. Now: B, then A." (`None` when the computer shows no order).
fn order_words(before: &[String], after: &[String]) -> Option<String> {
    if before.is_empty() || after.is_empty() {
        return None;
    }
    Some(format!("Before: {}. Now: {}.", before.join(", then "), after.join(", then ")))
}

impl ComputerPanel {
    pub fn new(port: Box<dyn ComputerPort>) -> ComputerPanel {
        ComputerPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, pend: None, choices: Vec::new(), order_note: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

/// A calendar date (UTC) from seconds since the epoch.
pub fn date(t: i64) -> String {
    if t <= 0 {
        return "unknown".into();
    }
    let z = t.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y}-{m:02}-{d:02}")
}

const NO_PROFILE: &str = "This install keeps no per-computer settings here.";

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "This computer");
            return self.say(false, "Only administrators can change this.");
        }
        // the startup disk keys work without a per-computer profile folder
        let start = match a {
            Act::Start(StartupAct::Register) => Some((StartupAct::Register, "Make IYAKKI's own entry in this computer's boot menu for the volume it is running from? One firmware boot entry described \"IYAKKI\" is written; other systems' entries and the boot order stay as they are (it is added last).")),
            Act::Start(StartupAct::First) => Some((StartupAct::First, "Make IYAKKI start first on this computer? IYAKKI's entry goes first in the firmware's boot order (it is made when missing); the other entries keep their order and the old order is saved, `v` puts it back.")),
            Act::Start(StartupAct::Next) => Some((StartupAct::Next, "Start IYAKKI at the next restart only? The firmware's one-time next boot is set to IYAKKI; the boot order does not change.")),
            Act::Start(StartupAct::Revert) => Some((StartupAct::Revert, "Put the earlier boot order back and cancel a pending one-time start? IYAKKI's entry stays in the boot menu.")),
            Act::RebootInto => {
                let on = !self.port.reboot_into();
                Some((StartupAct::RebootInto(on), if on { "Switch on \"Restart into IYAKKI\"? A restart asked through `iyakki dev reboot` then sets the firmware's one-time next boot to IYAKKI first, so a dual-boot computer does not start the other system." } else { "Switch off \"Restart into IYAKKI\"? A restart through `iyakki dev reboot` is left to the firmware's own order." }))
            }
            _ => None,
        };
        if let Some((act, text)) = start {
            self.pend = Some(Pend::Start(act));
            m.ask(2, "Startup disk", text, "Yes, change it", true);
            return;
        }
        let Some(f) = self.port.facts() else { return self.say(false, NO_PROFILE) };
        match a {
            Act::Share(i) => {
                let Some(k) = f.kinds.get(i) else { return };
                match self.port.set_shared(&k.key, !k.shared) {
                    Ok(msg) => {
                        self.port.audit("settings.computer.sharing", &format!("{}={}", k.key, !k.shared));
                        self.say(true, msg);
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Reset => {
                self.pend = Some(Pend::Reset);
                m.ask(2, "Reset this computer", &format!("Put the sound, display, keyboard, microphone, GPU and power settings of {} back to automatic? The settings of your other computers stay as they are.", f.me_label), "Yes, reset", true);
            }
            Act::Copy | Act::Forget => {
                let others = f.others();
                if others.is_empty() {
                    return self.say(false, "No other computer has used this install yet.");
                }
                let labels: Vec<String> = others.iter().map(|(id, l)| format!("{l} ({id})")).collect();
                let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                let (kind, title) = if a == Act::Copy { (0, "Copy settings from") } else { (1, "Forget computer") };
                self.choices = others;
                m.open_form(kind, ModalForm::new(A_FORM, title).choice("Computer", &refs, 0, ""));
            }
            _ => {}
        }
    }

    /// A computer was picked from the list: ask before copying from it or forgetting it.
    fn picked(&mut self, kind: u8, f: &ModalForm, m: &mut Modals<u8>) {
        let Some((id, label)) = self.choices.get(f.choice_of(0)).cloned() else { return };
        let Some(me) = self.port.facts() else { return };
        if kind == 0 {
            self.pend = Some(Pend::Copy(id));
            m.ask(2, "Copy settings", &format!("Replace the sound, display, keyboard, microphone, GPU and power settings of {} with those of {}? Kinds you share between computers are not touched.", me.me_label, label), "Yes, copy", true);
        } else {
            self.pend = Some(Pend::Forget(id));
            m.ask(2, "Forget computer", &format!("Forget {label}? Its saved settings are deleted; if it is used again it starts from automatic. Nothing of yours is deleted."), "Yes, forget", true);
        }
    }

    fn confirmed(&mut self) {
        let Some(p) = self.pend.take() else { return };
        if !self.port.is_admin() {
            return self.say(false, "Only administrators can change this.");
        }
        let (r, what) = match &p {
            Pend::Copy(id) => (self.port.copy_from(id), format!("copy {id}")),
            Pend::Reset => (self.port.reset(), "reset".to_string()),
            Pend::Forget(id) => (self.port.forget(id), format!("forget {id}")),
            Pend::Start(a) => {
                let what = match a {
                    StartupAct::Register => "startup disk: register".to_string(),
                    StartupAct::First => "startup disk: first".to_string(),
                    StartupAct::Next => "startup disk: next".to_string(),
                    StartupAct::Revert => "startup disk: revert".to_string(),
                    StartupAct::RebootInto(on) => format!("startup disk: restart into IYAKKI {}", if *on { "on" } else { "off" }),
                };
                let before = self.port.startup_order();
                let r = self.port.startup_apply(*a).map(|m| match a {
                    StartupAct::RebootInto(true) => "Restarts through `iyakki dev reboot` now start IYAKKI once.".to_string(),
                    StartupAct::RebootInto(false) => "Restarts through `iyakki dev reboot` are left to the firmware's own order.".to_string(),
                    _ => m,
                });
                if r.is_ok() {
                    self.order_note = match a {
                        StartupAct::RebootInto(on) => Some(format!("Restart into IYAKKI: {}. {}", if *on { "on" } else { "off" }, if *on { "A restart through `iyakki dev reboot` starts IYAKKI once." } else { "A restart through `iyakki dev reboot` is left to the firmware's own order." })),
                        _ => order_words(&before, &self.port.startup_order()).or(self.order_note.take()),
                    };
                }
                (r, what)
            }
        };
        self.port.audit("settings.computer", &what);
        match r {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let admin = self.port.is_admin();
        let sink = SInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let facts = self.port.facts();
        match &facts {
            None => y = ink.para(c, 0.0, y, w, "No per-computer settings are kept here (a cloud instance, or the profile folder could not be opened).", TypeRole::Body, Tone::Muted, TextStyle::Regular),
            Some(f) => {
                let seen = f.me_seen.map(|(boots, first, last)| format!("Started {} time{} on it \u{b7} first seen {} \u{b7} last seen {}", boots, if boots == 1 { "" } else { "s" }, date(first), date(last))).unwrap_or_default();
                y = ink.para(c, 0.0, y, w, &f.me_label, TypeRole::Heading, Tone::Text, TextStyle::Bold);
                if !seen.is_empty() {
                    y = ink.para(c, 0.0, y, w, &seen, TypeRole::Small, Tone::Muted, TextStyle::Regular);
                }
                let mut rows: Vec<SRow> = f.kinds.iter().enumerate().map(|(i, k)| SRow::new(&k.label, if k.shared { "shared by all computers" } else { "per computer" }, Control::Switch(!k.shared), acts.reg(Act::Share(i)))).collect();
                if !admin {
                    rows.push(SRow::new("Only administrators change these.", "", Control::Value(String::new()), 0));
                }
                y = rows::draw(sink, c, 0.0, y, w, &Group::new("Remembered separately for each computer", rows));
                let acts_rows = vec![
                    SRow::new("Copy settings from\u{2026}", "From another computer this install has seen.", Control::Chevron, acts.reg(Act::Copy)),
                    SRow::new("Reset this computer", "Back to automatic.", Control::Chevron, acts.reg(Act::Reset)),
                    SRow::new("Forget a computer\u{2026}", "Remove one it has seen.", Control::Chevron, acts.reg(Act::Forget)),
                ];
                y = rows::draw(sink, c, 0.0, y, w, &Group::new("This computer's settings", acts_rows));
            }
        }
        if let Some(n) = self.order_note.clone() {
            y = ink.para(c, 0.0, y, w, &n, TypeRole::Small, Tone::Text, TextStyle::Regular);
        }
        let disk = vec![
            SRow::new("Make IYAKKI's own entry", &self.port.startup_line(), Control::Chevron, acts.reg(Act::Start(StartupAct::Register))),
            SRow::new("Start IYAKKI first", "Each of these asks first.", Control::Chevron, acts.reg(Act::Start(StartupAct::First))),
            SRow::new("Start IYAKKI next time", "", Control::Chevron, acts.reg(Act::Start(StartupAct::Next))),
            SRow::new("Put the old order back", "", Control::Chevron, acts.reg(Act::Start(StartupAct::Revert))),
            SRow::new("Restart into IYAKKI", "The next restart comes back here.", Control::Switch(self.port.reboot_into()), acts.reg(Act::RebootInto)),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Startup disk", disk));
        if let Some(f) = &facts {
            let seen: Vec<SRow> = f.all.iter().map(|(id, label, last)| {
                let here = *id == f.me_id;
                SRow::new(&format!("{}{}", label, if here { " (this computer)" } else { "" }), &format!("last seen {}", date(*last)), Control::Value(String::new()), 0).tone(if here { STone::Good } else { STone::Text })
            }).collect();
            y = rows::draw(sink, c, 0.0, y, w, &Group::new("Computers this install has seen", seen));
        }
        y
    }
}

impl SettingsPanel for ComputerPanel {
    fn id(&self) -> &'static str {
        "computer"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["thiscomputer", "computers"]
    }
    fn title(&self) -> String {
        "This computer".into()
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
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "ComputerPort"
    }
    fn summary(&self) -> Option<String> {
        self.st.port.facts().map(|f| format!("This computer: {}", f.me_label))
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the two readings and the per-computer or shared switch run here (the switch is the page's own `Act::Share`: same right, same audit line,
    /// and it changes nothing when the kind is already as asked). Copy, reset, forget and every change of the firmware's boot menu ask a question of the
    /// person on the page (a list of computers, a yes), so a tool does not run them: it says so in words.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "this_computer_status" => match self.st.port.facts() {
                None => Ok("No per-computer settings are kept here.".into()),
                Some(f) => {
                    let kinds: Vec<String> = f.kinds.iter().map(|k| format!("{}: {}", k.label, if k.shared { "shared by all" } else { "per computer" })).collect();
                    let seen: Vec<String> = f.all.iter().map(|(id, l, last)| format!("{}{} (last seen {})", l, if *id == f.me_id { " (this computer)" } else { "" }, date(*last))).collect();
                    let boots = f.me_seen.map(|(n, first, last)| format!(" Started {n} time{} on it, first seen {}, last seen {}.", if n == 1 { "" } else { "s" }, date(first), date(last))).unwrap_or_default();
                    Ok(format!("This computer is {}.{boots} Kept per computer or shared: {}. Computers this install has seen: {}.", f.me_label, kinds.join(", "), seen.join(", ")))
                }
            },
            "startup_disk_status" => {
                let order = self.st.port.startup_order();
                let mut said = self.st.port.startup_line();
                if !order.is_empty() {
                    said.push_str(&format!(" Boot order: {}.", order.join(", then ")));
                }
                said.push_str(&format!(" Restart into IYAKKI is {}.", if self.st.port.reboot_into() { "on" } else { "off" }));
                Ok(said)
            }
            "this_computer_set_sharing" => {
                let a = Args::parse(args_json)?;
                let (Some(kind), Some(shared)) = (a.str("kind"), a.bool("shared")) else { return Err("Say the kind (for example sound) and shared (true or false).".into()) };
                if !self.st.port.is_admin() {
                    self.st.port.audit("settings.denied", "This computer");
                    return Err("Only administrators can change this.".into());
                }
                let Some(f) = self.st.port.facts() else { return Err(NO_PROFILE.into()) };
                let Some(k) = f.kinds.iter().find(|k| k.key == kind || k.label.eq_ignore_ascii_case(kind)) else {
                    return Err(format!("There is no kind {kind}: {}.", f.kinds.iter().map(|k| k.key.as_str()).collect::<Vec<_>>().join(", ")));
                };
                if k.shared == shared {
                    return Ok(format!("{} is already {}.", k.label, if shared { "shared by all" } else { "kept per computer" }));
                }
                let said = self.st.port.set_shared(&k.key, shared)?;
                self.st.port.audit("settings.computer.sharing", &format!("{}={shared}", k.key));
                Ok(said)
            }
            "this_computer_copy_from" | "this_computer_reset" | "startup_disk_register" | "startup_disk_set" => {
                Err("This asks the person a question on the page (a list of computers or a yes), so it is done there, not by a tool.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("this_computer_status", "Say which computer this is, which kinds of settings are kept per computer and which computers the install has seen. Changes nothing.", none, false),
            ToolSpec::new("this_computer_set_sharing", "Keep one kind of setting per computer or share it by all (administrators).", r#"{"type":"object","properties":{"kind":{"type":"string"},"shared":{"type":"boolean"}},"required":["kind","shared"]}"#, true),
            ToolSpec::new("this_computer_copy_from", "Copy another computer's settings here (administrators).", r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#, true),
            ToolSpec::new("this_computer_reset", "Put this computer's settings back to automatic (administrators).", none, true),
            ToolSpec::new("startup_disk_status", "Say what the firmware starts and the order of its boot entries. Changes nothing.", none, false),
            ToolSpec::new("startup_disk_register", "Make IYAKKI's own entry in the firmware's boot menu (administrators).", none, true),
            ToolSpec::new("startup_disk_set", "Start IYAKKI first, at the next restart only, or put the old order back (administrators).", r#"{"type":"object","properties":{"action":{"type":"string"}},"required":["action"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => {
                    self.st.picked(k, &f, &mut self.modals);
                    f.clear_secrets();
                }
                Out::Yes(_) => self.st.confirmed(),
                Out::No(_) => {
                    self.st.pend = None;
                    self.st.say(true, "Nothing was changed.");
                }
                Out::None | Out::Picked(..) => {}
            }
            return Flow::Stay;
        }
        let key = |c: char| match c {
            'c' => Some(Act::Copy),
            'r' => Some(Act::Reset),
            'f' => Some(Act::Forget),
            'e' => Some(Act::Start(StartupAct::Register)),
            'b' => Some(Act::Start(StartupAct::First)),
            'n' => Some(Act::Start(StartupAct::Next)),
            'v' => Some(Act::Start(StartupAct::Revert)),
            'w' => Some(Act::RebootInto),
            c => SHARE_KEYS.iter().position(|k| *k == c).map(Act::Share),
        };
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char(c)) if key(*c).is_some() => {
                if let Some(a) = key(*c) {
                    self.st.act(a, &mut self.modals);
                }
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
