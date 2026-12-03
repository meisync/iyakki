//! Settings -> App events as a `SettingsPanel` (deep link `tab:appevents`, alias `events`): which events each app listens to. One row per registration of the
//! signed-in person's apps: the app, the event, what it lets the app hear (the scope the app holds), how many events wait for it, and a switch. The switch goes
//! through the core; an event switched off is neither queued nor delivered. The person can also take the permission an event needs away from the app (asked first;
//! the registration ends and the app is told). Every change is audited by names. Nothing here reads a payload.
//!
//! Keys: Up and Down choose; Enter or `t` turn off or on, `p` take its permission away. Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got};
use crate::ports::{AppEventsPort, EventRow};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "apps events listen notifications news online offline battery power network changes register switch off scope permission missed late queue";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize),
    Toggle,
    Revoke,
    RevokeYes,
}

pub struct AppEventsPanel {
    port: Box<dyn AppEventsPort>,
    fr: Frame<Act, ()>,
    rows: Vec<EventRow>,
    target: Option<EventRow>,
}

impl AppEventsPanel {
    pub fn new(port: Box<dyn AppEventsPort>) -> AppEventsPanel {
        let mut p = AppEventsPanel { port, fr: Frame::new(), rows: Vec::new(), target: None };
        p.refresh();
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn asking(&self) -> Option<String> {
        self.fr.ask_text()
    }

    fn refresh(&mut self) {
        self.rows = self.port.rows();
        self.fr.clamp_sel(self.rows.len());
    }

    fn act(&mut self, a: Act) {
        if let Act::Row(i) = a {
            self.fr.sel = i;
            return;
        }
        if a == Act::RevokeYes {
            let Some(r) = self.target.take() else { return };
            match self.port.take_permission(&r.app, &r.event) {
                Ok(scope) => {
                    self.port.audit("appevents.permission", &format!("{} {scope} taken away", r.app));
                    self.fr.ok(format!("{} can no longer use {scope}. It was told, and what it registered for with it has ended.", r.app));
                }
                Err(e) => self.fr.fail(e),
            }
            return self.refresh();
        }
        let Some(r) = self.rows.get(self.fr.sel).cloned() else { return self.fr.fail("Nothing is chosen.") };
        match a {
            Act::Toggle => {
                let on = !r.enabled;
                match self.port.set_enabled(&r.app, &r.event, &r.filter, on) {
                    Ok(()) => {
                        self.port.audit("appevents.switch", &format!("{} {} {}", r.app, r.event, if on { "on" } else { "off" }));
                        self.fr.ok(if on { format!("{} hears {} again.", r.app, r.event) } else { format!("{} no longer hears {}. Nothing waits for it.", r.app, r.event) });
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Revoke => {
                self.fr.ask(Act::RevokeYes, "Take its permission away", &format!("Take the permission {} needs for {} away? The registration ends and the app is told.", r.event, r.app), "Take away", true);
                self.target = Some(r);
            }
            _ => {}
        }
        self.refresh();
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if self.rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No app listens to events yet. An app registers for the events it needs; you see each one here and can switch it off.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sel = self.fr.sel.min(self.rows.len() - 1);
        for (i, r) in self.rows.clone().iter().enumerate() {
            let what = if r.filter.is_empty() { r.event.clone() } else { format!("{} ({})", r.event, r.filter) };
            let state = if r.enabled { format!("{} waiting", r.pending) } else { "switched off".to_string() };
            let id = self.fr.reg(Act::Row(i));
            y = ink.tap(c, 0.0, y, w, &format!("{}: {what} \u{b7} {} \u{b7} {state}", r.app, r.gives), if r.enabled { Tone::Text } else { Tone::Muted }, id, Some(i == sel));
        }
        let on = self.rows.get(sel).is_some_and(|r| r.enabled);
        let b = vec![(if on { "Turn off" } else { "Turn on" }.to_string(), self.fr.reg(Act::Toggle), true), ("Take its permission away".to_string(), self.fr.reg(Act::Revoke), false)];
        ink.buttons(c, 0.0, y, w, &b)
    }
}

impl SettingsPanel for AppEventsPanel {
    fn id(&self) -> &'static str {
        "appevents"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["events"]
    }
    fn title(&self) -> String {
        "App events".into()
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
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "AppEventsPort"
    }
    fn summary(&self) -> Option<String> {
        let r = self.port.rows();
        Some(format!("{} registration(s), {} waiting", r.len(), r.iter().map(|x| x.pending).sum::<usize>()))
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
            "app_events_list" => {
                let rows = self.port.rows();
                if rows.is_empty() {
                    return Ok("No app listens to an event.".into());
                }
                let lines: Vec<String> = rows.iter().map(|r| format!("{} listens to {}{} ({}), gives {}, {} waiting", r.app, r.event, if r.filter.is_empty() { String::new() } else { format!(" [{}]", r.filter) }, if r.enabled { "on" } else { "off" }, r.gives, r.pending)).collect();
                Ok(lines.join("; "))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("app_events_list", "List which events each app listens to, what each lets it hear and how many wait. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("app_events_switch", "Switch one app's event on or off. The person is asked.", r#"{"type":"object","properties":{"app":{"type":"string"},"event":{"type":"string"},"on":{"type":"boolean"}},"required":["app","event","on"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Tick => self.refresh(),
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(..) | Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.rows.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Enter | UiKey::Char('t') => self.act(Act::Toggle),
                    UiKey::Char('p') => self.act(Act::Revoke),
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
