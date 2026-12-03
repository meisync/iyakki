//! Settings -> Apps access as a `SettingsPanel` (deep link `tab:appaccess`, alias `permissions`; administrators): what installed apps were allowed at install (app,
//! capability, who approved it), a button to take one away, a time limit for a grant, and below it the access log of this computer (who, which app, what, which
//! target, when, allowed or refused). The log is kept on this machine, holds no pictures and no content, and is bounded. A change applies at the app's next call.
//! Built-in apps hold their access by a signed table and are not listed.
//!
//! Keys: Up and Down choose; `r` or Delete take it away, `e` a time limit, `c` clear the log. Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{AppAccessPort, Grant};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "apps access permissions capabilities revoke approved camera view log who used when allowed refused denied audit privacy webcam";

const LOG_LINES: usize = 40;
const ADMIN_ONLY: &str = "Only an administrator may change what apps may use.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize),
    Revoke,
    Limit,
    Clear,
}

pub struct AppAccessPanel {
    port: Box<dyn AppAccessPort>,
    fr: Frame<Act, (String, String)>,
    grants: Vec<Grant>,
}

impl AppAccessPanel {
    pub fn new(port: Box<dyn AppAccessPort>) -> AppAccessPanel {
        let mut p = AppAccessPanel { port, fr: Frame::new(), grants: Vec::new() };
        p.refresh();
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    fn refresh(&mut self) {
        self.grants = self.port.grants();
        self.fr.clamp_sel(self.grants.len());
    }

    fn act(&mut self, a: Act) {
        if let Act::Row(i) = a {
            self.fr.sel = i;
            return;
        }
        if !self.port.is_admin() {
            return self.fr.fail(ADMIN_ONLY);
        }
        match a {
            Act::Clear => {
                self.port.clear_log();
                self.port.audit("access.log.clear", "the access log was emptied");
                self.fr.ok("The access log is empty.");
            }
            Act::Revoke | Act::Limit => {
                let Some(g) = self.grants.get(self.fr.sel).cloned() else { return self.fr.fail("Nothing is chosen.") };
                if g.revoked {
                    return if a == Act::Revoke { self.fr.ok(format!("{} was already taken away from {}.", g.capability, g.app)) } else { self.fr.fail(format!("{} was taken away from {}: there is nothing to limit.", g.capability, g.app)) };
                }
                if a == Act::Limit {
                    let f = ModalForm::new(A_FORM, &format!("Time limit for {} on {}", g.capability, g.app)).text("Hours it may still use it (1 to 8784; empty: no limit)", "", "for example 24");
                    return self.fr.open_form(f, (g.installation, g.capability));
                }
                match self.port.revoke(&g.installation, &g.capability) {
                    Ok(true) => {
                        self.port.audit("access.revoke", &format!("{} {} {} (approved by {})", g.app, g.version, g.capability, g.who));
                        self.fr.ok(format!("{} can no longer use {}. It applies at its next try.", g.app, g.capability));
                    }
                    Ok(false) => self.fr.ok(format!("{} was already taken away from {}.", g.capability, g.app)),
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Row(_) => {}
        }
        self.refresh();
    }

    fn submit(&mut self, tag: (String, String), f: ModalForm) {
        let text = f.value(0);
        let hours = match text.trim() {
            "" => None,
            t => match t.parse::<u32>().ok().filter(|h| (1..=8784).contains(h)) {
                Some(h) => Some(h),
                None => return self.fr.refuse(tag, f, "Hours: a whole number from 1 to 8784, or empty for no limit."),
            },
        };
        match self.port.limit(&tag.0, &tag.1, hours) {
            Ok(true) => {
                self.port.audit("access.limit", &format!("{} {} {}", tag.0, tag.1, hours.map_or("no limit".to_string(), |h| format!("{h} h"))));
                self.fr.ok(match hours {
                    Some(h) => format!("{} may be used for {h} more hour(s). It applies at the app's next try.", tag.1),
                    None => format!("{} has no time limit now.", tag.1),
                });
            }
            Ok(false) => {
                let why = format!("{} is not held now, so no limit was set.", tag.1);
                self.fr.refuse(tag, f, &why)
            }
            Err(e) => self.fr.refuse(tag, f, &e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        let sel = self.fr.sel.min(self.grants.len().saturating_sub(1));
        if self.grants.is_empty() {
            y = ink.para(c, 0.0, y, w, "No installed app has device access yet (default apps are not listed).", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, g) in self.grants.clone().iter().enumerate() {
            let id = self.fr.reg(Act::Row(i));
            let line = format!("{}: {}{} \u{b7} version {} \u{b7} approved by {}", g.app, g.capability, if g.revoked { " [taken away]" } else { "" }, g.version, g.who);
            y = ink.tap(c, 0.0, y, w, &line, if g.revoked { Tone::Muted } else { Tone::Text }, id, Some(i == sel));
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        for (l, a) in [("Take it away", Act::Revoke), ("Time limit", Act::Limit), ("Clear the log", Act::Clear)] {
            let id = self.fr.reg(a);
            b.push((l.into(), id, false));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        y = ink.section(c, 0.0, y, w, "Who used what (kept on this computer only; no pictures, no content)");
        let log = self.port.log(LOG_LINES);
        if log.is_empty() {
            y = ink.para(c, 0.0, y, w, "Nothing has been used yet.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        for e in log {
            let verdict = if e.allowed { "allowed".to_string() } else { format!("refused ({})", e.reason) };
            y = ink.para(c, 0.0, y, w, &format!("{}  {} \u{b7} {} \u{b7} {} {} \u{b7} {verdict}", e.when, e.person, e.app, e.capability, e.target), TypeRole::Small, if e.allowed { Tone::Muted } else { Tone::Bad }, TextStyle::Regular);
        }
        y
    }
}

impl SettingsPanel for AppAccessPanel {
    fn id(&self) -> &'static str {
        "appaccess"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["permissions"]
    }
    fn title(&self) -> String {
        "Apps access".into()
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
        "AppAccessPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.port.grants().iter().filter(|g| !g.revoked).count();
        Some(format!("{n} grant(s) held by installed apps"))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    // F-SDK-2900: the panel's READ tool runs here (a status line from the port). The changing tools keep going through the core's own tool and its card,
    // so no step of a cycled value is audited here. To remove: delete `run_tool` and `runs_tools` below.
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "appaccess_list" => {
                let g = self.port.grants();
                if g.is_empty() {
                    return Ok("No app holds a permission.".into());
                }
                let lines: Vec<String> = g.iter().map(|g| format!("{} {} ({}) holds {}{}", g.app, g.version, g.who, g.capability, if g.revoked { " (taken away)" } else { "" })).collect();
                Ok(lines.join("; "))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("appaccess_list", "List what installed apps were allowed to use and who approved it, with the latest lines of the access log. Changes nothing.", none, false),
            ToolSpec::new("appaccess_revoke", "Take one capability away from one installed app. The person is asked.", r#"{"type":"object","properties":{"app":{"type":"string"},"capability":{"type":"string"}},"required":["app","capability"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Tick => self.refresh(),
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(t, f) => {
                self.submit(t, f);
                self.refresh();
            }
            Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.grants.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Delete | UiKey::Char('r') => self.act(Act::Revoke),
                    UiKey::Char('e') => self.act(Act::Limit),
                    UiKey::Char('c') => self.act(Act::Clear),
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
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
