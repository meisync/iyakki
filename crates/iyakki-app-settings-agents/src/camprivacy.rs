//! Settings -> Camera privacy as a `SettingsPanel` (deep link `tab:cameraprivacy`, alias `privacy`; every signed-in person, for their own cameras): the camera yes
//! answers kept for apps (D-CAM-CONSENT-ALL-1212): one small row per app with how long the yes lasts (always, this session, while the app is open), the cameras it
//! names, and a Revoke button on the row. A revoked app asks again on its card at its next view. The page cannot add or widen a yes (only the card at a view does).
//! Every revoke is audited by names (`cameras.consent.revoke`).
//!
//! Keys: Up and Down choose; `r` or Delete revoke the chosen row. Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::{Radius, Space};

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got};
use crate::ports::{CamPrivacyPort, CamPrivacyRow};
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "camera privacy cameras permission allow always session while open once revoke webcam stereo apps consent yes kept";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize),
    Revoke(usize),
}

pub struct CamPrivacyPanel {
    port: Box<dyn CamPrivacyPort>,
    fr: Frame<Act, ()>,
    rows: Vec<CamPrivacyRow>,
}

impl CamPrivacyPanel {
    pub fn new(port: Box<dyn CamPrivacyPort>) -> CamPrivacyPanel {
        let mut p = CamPrivacyPanel { port, fr: Frame::new(), rows: Vec::new() };
        p.refresh();
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    fn refresh(&mut self) {
        self.rows = self.port.rows();
        self.fr.clamp_sel(self.rows.len());
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Row(i) => self.fr.sel = i,
            Act::Revoke(i) => {
                let Some(r) = self.rows.get(i).cloned() else { return self.fr.fail("Nothing is chosen.") };
                match self.port.revoke(&r.app) {
                    Ok(()) => {
                        self.port.audit("cameras.consent.revoke", &r.app);
                        self.fr.ok(format!("{} was taken back. It asks again the next time it wants to show your cameras.", r.app));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
        }
        self.refresh();
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        y = ink.para(c, 0.0, y, w, "Apps that may show your cameras without asking every time. A camera card offers: Always, While this app is open, This session, Just this once. Revoke makes an app ask again.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if self.rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No app has a kept yes: every app asks on its card.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let (m, th) = (ink.m, ink.th);
        let sel = self.fr.sel.min(self.rows.len() - 1);
        let size = m.size(TypeRole::Small);
        let label = m.size(TypeRole::Label);
        let h = m.min_target();
        let bw = c.measure(label, "Revoke", TextStyle::Bold) + 2.0 * m.gap(Space::Lg);
        for (i, r) in self.rows.clone().iter().enumerate() {
            let rect = Rect::new(0.0, y, w, h);
            iyakki_ui_sdk::widgets::surface(c, th, m, rect, th.card, Radius::Sm, false);
            let text = format!("{}: {} ({})", r.app, r.cameras, r.scope);
            let tw = (w - bw - 3.0 * m.gap(Space::Sm)).max(0.0);
            c.clipped(Rect::new(m.gap(Space::Sm), y, tw, h), &mut |cc| {
                cc.text(m.gap(Space::Sm), y + (h - size) / 2.0, size, if i == sel { th.text } else { th.muted }, &text, TextStyle::Regular);
            });
            let id = self.fr.reg(Act::Row(i));
            c.hit(Rect::new(0.0, y, tw + m.gap(Space::Sm), h), Hit::new(id, text, Role::Button));
            let rv = self.fr.reg(Act::Revoke(i));
            iyakki_ui_sdk::widgets::button(c, th, m, Rect::new(w - bw - m.gap(Space::Sm), y, bw, h), "Revoke", rv, false);
            y += h + m.gap(Space::Xs);
        }
        y
    }
}

impl SettingsPanel for CamPrivacyPanel {
    fn id(&self) -> &'static str {
        "cameraprivacy"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["privacy"]
    }
    fn title(&self) -> String {
        "Camera privacy".into()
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
        "CamPrivacyPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.port.rows().len();
        Some(if n == 0 { "every app asks".to_string() } else { format!("{n} app(s) with a kept yes") })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "camera_consent_status" => {
                let rows = self.port.rows();
                if rows.is_empty() {
                    return Ok("No app has a kept yes for your cameras: each one asks on its card.".into());
                }
                Ok(rows.iter().map(|r| format!("{}: {} ({})", r.app, r.cameras, r.scope)).collect::<Vec<_>>().join("; "))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("camera_consent_status", "List the apps that hold a kept camera yes (app, cameras, how long). Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("camera_consent_revoke", "Take back the kept camera yes of one app. The person is asked.", r#"{"type":"object","properties":{"app":{"type":"string"}},"required":["app"]}"#, true),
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
                    UiKey::Char('r') | UiKey::Delete => {
                        let i = self.fr.sel;
                        self.act(Act::Revoke(i))
                    }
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
