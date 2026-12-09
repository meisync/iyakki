//! Settings -> Security as a `SettingsPanel` (deep link `tab:security`, F-PQ-03, decision D-PQ-4): one group of rows, one row per endpoint this machine runs
//! ("Relay", "Remote access", "Connector", ...), each a switch with the line `Post-quantum key exchange: on` (or `off`), the group name of the last
//! connection and, when there were any, how many connections the other side did not offer the hybrid on. Everyone signed in sees the page; the switches are
//! for administrators (the core checks and audits too). Names and numbers only: never an address, a certificate or a key. The chat tools:
//! `security_pq_status` (reads, free) and `security_pq_set` (asks).
//!
//! The hybrid X25519MLKEM768 is offered, never required (D-PQ-2): a switch that is off offers only the classical groups; nothing is refused because of it.
//! To remove: delete this file, `secport.rs`, the `security` entries of `lib.rs` and the real port in the shell adapter.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Shell};
use crate::ports::{PqRow, SecurityPort};
use iyakki_settings_panel::cards::Ink as SInk;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "security post-quantum quantum key exchange hybrid x25519mlkem768 mlkem tls encryption endpoints downgrade fallback";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Flip the switch of the endpoint at this place in the list.
    Flip(usize),
}

pub struct SecurityPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn SecurityPort>,
    status: Option<(bool, String)>,
}

impl SecurityPanel {
    pub fn new(port: Box<dyn SecurityPort>) -> SecurityPanel {
        SecurityPanel { shell: Shell::default(), st: State { port, status: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
}

/// The line of one endpoint (the same words as `PqEndpoint::line` of the core's facet).
fn line(r: &PqRow) -> String {
    let mut s = format!("{}: Post-quantum key exchange: {}", r.label, if r.on { "on" } else { "off" });
    if r.downgrades > 0 {
        s.push_str(&format!(" (the other side did not offer it on {} connection{})", r.downgrades, if r.downgrades == 1 { "" } else { "s" }));
    }
    s
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn rows(&mut self) -> Vec<PqRow> {
        match self.port.rows() {
            Ok(r) => r,
            Err(e) => {
                self.say(false, e);
                Vec::new()
            }
        }
    }

    /// The change of one endpoint (a tap, or the tool): administrators only; the audit line names the endpoint and the new state, nothing else.
    fn set(&mut self, endpoint: &str, on: bool) -> Result<(), String> {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Security");
            return Err("Only administrators can change this.".into());
        }
        self.port.set(endpoint, on)?;
        self.port.audit("settings.security", &format!("{endpoint} {}", if on { "on" } else { "off" }));
        Ok(())
    }

    fn act(&mut self, a: Act) {
        let Act::Flip(i) = a;
        let rows = self.rows();
        let Some(r) = rows.get(i) else { return };
        match self.set(&r.endpoint, !r.on) {
            Ok(()) => self.say(true, "Saved. It takes effect for the next connection."),
            Err(e) => self.say(false, e),
        }
    }

    fn describe(&mut self) -> String {
        let rows = self.rows();
        if rows.is_empty() {
            return "No endpoint is listed.".into();
        }
        rows.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let rows = self.rows();
        let y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        if rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No endpoint is listed by this computer.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let admin = self.port.is_admin();
        let sink = SInk { th: ink.th, m: ink.m };
        let list: Vec<SRow> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut sub = format!("Post-quantum key exchange: {}", if r.on { "on" } else { "off" });
                if let Some(g) = &r.last_group {
                    sub.push_str(&format!(" · last connection {g}"));
                }
                if r.downgrades > 0 {
                    sub.push_str(&format!(" · the other side did not offer it on {} connection{}", r.downgrades, if r.downgrades == 1 { "" } else { "s" }));
                }
                if !admin {
                    sub.push_str(" · administrators change this");
                }
                SRow::new(&r.label, &sub, Control::Switch(r.on), acts.reg(Act::Flip(i)))
            })
            .collect();
        rows::draw(sink, c, 0.0, y, w, &Group::new("Post-quantum key exchange", list))
    }
}

impl SettingsPanel for SecurityPanel {
    fn id(&self) -> &'static str {
        "security"
    }
    fn title(&self) -> String {
        "Security".into()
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
        "SecurityPort"
    }
    fn summary(&self) -> Option<String> {
        let rows = self.st.port.rows().ok()?;
        let on = rows.iter().filter(|r| r.on).count();
        Some(format!("Post-quantum key exchange on for {on} of {} endpoints", rows.len()))
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("security_pq_status", "Say, for each endpoint of this computer (relay, remote access, connector, web service, ...), whether it offers the post-quantum key exchange X25519MLKEM768, the key exchange group of its last connection and how many connections ended without it. Names and numbers only. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("security_pq_set", "Turn the post-quantum key exchange offer of ONE endpoint on or off (administrators; the person approves a card first). On is the default; off exists only to test or to work around a peer that cannot read it. A peer without it still connects either way.", r#"{"type":"object","required":["endpoint","on"],"properties":{"endpoint":{"type":"string","description":"The endpoint's name as security_pq_status lists it, for example remote or relay."},"on":{"type":"boolean"}}}"#, true),
        ]
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "security_pq_status" => Ok(self.st.describe()),
            "security_pq_set" => {
                let a = Args::parse(args_json)?;
                let endpoint = a.str("endpoint").ok_or("say `endpoint`, the name of the endpoint")?.to_string();
                let on = a.bool("on").ok_or("say `on`: true or false")?;
                self.st.set(&endpoint, on)?;
                Ok(format!("{endpoint}: post-quantum key exchange {}.", if on { "on" } else { "off" }))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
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
