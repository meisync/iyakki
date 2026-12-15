//! Settings -> Power as a `SettingsPanel` (deep link `tab:power`): the power profile (performance, balanced, power saver), sleep after the computer has been
//! idle, the lid and the power button, the fan card and a plain list of what this machine cannot do. Administrators change the choices (audited as
//! `settings.power`, the fan as `settings.fan`); everyone can read the page. A choice the machine cannot act on is greyed and the page says why in words.
//! Every choice is a card that a click, a tap or a key sets: `e` performance, `b` balanced, `v` power saver, `s` sleep, `w` sleep while busy, `l` lid,
//! `p` power button, `x` real sleep on a T2 Mac, `f` fan.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::Ink as SInk;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{Acts, Shell};
use crate::ports::{Done, PowerPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "power profile performance balanced saver sleep idle suspend lid close power button fan cooling cpu speed battery energy";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Profile(usize),
    Sleep,
    Busy,
    Lid,
    Button,
    Experimental,
    Fan,
}

pub struct PowerPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn PowerPort>,
    status: Option<(bool, String)>,
}

impl PowerPanel {
    pub fn new(port: Box<dyn PowerPort>) -> PowerPanel {
        PowerPanel { shell: Shell::default(), st: State { port, status: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn act(&mut self, a: Act) {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Power");
            return self.say(false, "Only administrators can change this.");
        }
        let f = self.port.facts();
        let r: Result<Done, String> = match a {
            Act::Profile(_) if !f.profiles => Err("The processor's speed cannot be read or changed here.".into()),
            Act::Profile(i) => self.port.set_profile(i),
            Act::Sleep => self.port.cycle_sleep(),
            Act::Busy => self.port.toggle_sleep_when_busy(),
            Act::Lid => self.port.cycle_lid(),
            Act::Button => self.port.cycle_button(),
            Act::Experimental if !f.t2 => return,
            Act::Experimental => self.port.toggle_sleep_experimental(),
            Act::Fan => self.port.toggle_fan(),
        };
        match r {
            Ok(d) => {
                self.port.audit(&d.action, &d.detail);
                self.say(true, d.said);
            }
            Err(e) => self.say(false, e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let f = self.port.facts();
        let admin = self.port.is_admin();
        let sink = SInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        if !f.cards.is_empty() {
            let rows: Vec<SRow> = f.cards.iter().enumerate().map(|(i, card)| SRow::new(&card.label, &card.help, if card.on { Control::Value("Chosen".into()) } else { Control::Chevron }, if card.on { 0 } else { acts.reg(Act::Profile(i)) })).collect();
            y = rows::draw(sink, c, 0.0, y, w, &Group::new("Power profile", rows));
        }
        let mut rows = Vec::new();
        let sleep_value = if f.sleep_after_min == 0 { "Never".to_string() } else { format!("After {} minutes", f.sleep_after_min) };
        let sleep_help = if f.t2 { "Experimental on this Mac: by default it only switches to the power saver profile. Never while something is running." } else { "Locks the session and sleeps. Never while a job is working. Touch to change the time." };
        rows.push(SRow::new("Sleep when idle", sleep_help, Control::Choice(sleep_value), acts.reg(Act::Sleep)));
        rows.push(SRow::new("Sleep even while something is running", "Off by default. Sleep then wins over a running install or job.", Control::Switch(f.sleep_when_busy), acts.reg(Act::Busy)));
        if f.lid {
            rows.push(SRow::new("Closing the lid", "Tap to change: nothing, lock or sleep. It sleeps only when nothing is running; otherwise it locks.", Control::Choice(f.lid_label.clone()), acts.reg(Act::Lid)));
        }
        rows.push(SRow::new("Power button", "Tap to change: power menu, lock, sleep or nothing.", Control::Choice(f.button_label.clone()), acts.reg(Act::Button)));
        if f.t2 {
            rows.push(SRow::new("Try sleep on this Mac (experimental)", "It may not wake on T2 Macs. If it does not wake, hold the power button.", Control::Switch(f.sleep_experimental), acts.reg(Act::Experimental)));
        }
        if let Some((on, line)) = &f.fan {
            rows.push(SRow::new("Fan control", &format!("{} Off by default.", line), Control::Switch(*on), acts.reg(Act::Fan)));
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Sleep and buttons", rows));
        // KI-12403: the card says what was chosen, the line what the processor reports; when they differ the page says so instead of contradicting itself
        let chosen = f.cards.iter().find(|c| c.on).map(|c| c.label.as_str());
        let now = match (&f.now, chosen) {
            (Some(p), Some(c)) if p != c => format!("{c} is chosen, but the processor reports the {p} profile now: its driver may not take the change, or the change has not reached it yet. Choose it again, or read this page again in a few seconds."),
            (Some(p), _) => format!("The processor is in the {p} profile now."),
            (None, _) => "The processor's speed cannot be read or changed here.".to_string(),
        };
        y = ink.para(c, 0.0, y, w, &now, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if !admin {
            y = ink.para(c, 0.0, y, w, "Only administrators change these.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        for l in &f.limits {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        y
    }
}

impl SettingsPanel for PowerPanel {
    fn id(&self) -> &'static str {
        "power"
    }
    fn title(&self) -> String {
        "Power".into()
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
        "PowerPort"
    }
    fn summary(&self) -> Option<String> {
        self.st.port.facts().now.map(|p| format!("Power profile: {p}"))
    }
    /// F-SDK-2900: this page runs its status tools and the profile and fan changes. To remove: delete this method and `run_tool`.
    fn runs_tools(&self) -> bool {
        true
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "power_settings_status" => {
                let f = self.st.port.facts();
                let now = f.now.clone().unwrap_or_else(|| "unknown (cannot be read here)".into());
                let sleep = if f.sleep_after_min == 0 { "never".to_string() } else { format!("after {} minutes", f.sleep_after_min) };
                Ok(format!("Power profile now: {now}. Sleep when idle: {sleep}. Closing the lid: {}. Power button: {}. {}", f.lid_label, f.button_label, f.limits.join(" ")).trim().to_string())
            }
            "power_settings_set" => {
                let a = Args::parse(args_json)?;
                // only the profile is changed by words today: sleep, lid and button are cycled on the page (F-SDK-2900 note)
                if a.has("sleep_after_min") || a.has("lid") || a.has("button") {
                    return Err("Sleep, the lid and the power button are changed on the Power page; this tool changes the profile.".into());
                }
                let Some(name) = a.str("profile") else { return Err("Say which profile: performance, balanced or power saver.".into()) };
                if !self.st.port.is_admin() {
                    self.st.port.audit("settings.denied", "Power");
                    return Err("Only administrators can change this.".into());
                }
                let f = self.st.port.facts();
                let Some(i) = f.cards.iter().position(|c| c.label.eq_ignore_ascii_case(name.trim())) else {
                    return Err(format!("No such profile. Choose one of: {}.", f.cards.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join(", ")));
                };
                self.st.act(Act::Profile(i));
                match self.st.status.take() {
                    Some((true, said)) => Ok(said),
                    Some((false, why)) => Err(why),
                    None => Ok("Saved.".into()),
                }
            }
            "fan_control_status" => Ok(match self.st.port.facts().fan {
                Some((on, line)) => format!("{} {line}", if on { "IYAKKI runs the fans." } else { "The firmware runs the fans." }),
                None => "This computer has no fan the system can run.".to_string(),
            }),
            "fan_control_set" => {
                let a = Args::parse(args_json)?;
                let Some(want) = a.bool("on") else { return Err("Say on: true or false.".into()) };
                if !self.st.port.is_admin() {
                    self.st.port.audit("settings.denied", "Power");
                    return Err("Only administrators can change this.".into());
                }
                let Some((now, _)) = self.st.port.facts().fan else { return Err("This computer has no fan the system can run.".into()) };
                if now != want {
                    self.st.act(Act::Fan);
                    if let Some((false, why)) = self.st.status.take() {
                        return Err(why);
                    }
                }
                Ok(if want { "IYAKKI runs the fans." } else { "The firmware runs the fans." }.into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("power_settings_status", "Say the power profile, sleep after idle, the lid and the power button, and what this computer cannot do. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("power_settings_set", "Change the power profile, sleep, the lid or the power button (administrators).", r#"{"type":"object","properties":{"profile":{"type":"string"},"sleep_after_min":{"type":"integer"},"lid":{"type":"string"},"button":{"type":"string"}}}"#, true),
            ToolSpec::new("fan_control_status", "Say whether IYAKKI or the firmware runs the fans. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("fan_control_set", "Let IYAKKI run the fans, or give them back to the firmware (administrators).", r#"{"type":"object","properties":{"on":{"type":"boolean"}}}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        let key = |c: char| match c {
            'e' => Some(Act::Profile(0)),
            'b' => Some(Act::Profile(1)),
            'v' => Some(Act::Profile(2)),
            's' => Some(Act::Sleep),
            'w' => Some(Act::Busy),
            'l' => Some(Act::Lid),
            'p' => Some(Act::Button),
            'x' => Some(Act::Experimental),
            'f' => Some(Act::Fan),
            _ => None,
        };
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char(c)) if key(*c).is_some() => {
                if let Some(a) = key(*c) {
                    self.st.act(a);
                }
            }
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
    }
}
