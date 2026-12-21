//! Settings -> Cameras as a `SettingsPanel` (deep link `tab:cameras`, aliases `webcam`, `webrtc`; every signed-in person, for their own cameras; D-CAM-WEBRTC-1216,
//! owner 2026-12-16): per camera, "Use for Browser calls" (one camera at a time: the one pages in the Browser see in calls and meetings), "Share as live stream" (a
//! switch per camera, only for a camera the person owns or one plugged into this computer) and "Always allow" / "Ask every time" (whether a start asks the camera card
//! each time). Everything is off until the person switches it on and nothing starts by itself. The two notes at the top are honest: "Engine not built here" while
//! the web engine of this image has no camera path, "Stream sender not built yet" while the core cannot send a stream. The page never opens a camera: it only keeps
//! choices through the core (docs/development/CAMERA-WEBRTC.md).

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got};
use crate::ports::{CamWebrtcPort, CamWebrtcView};
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "cameras camera webcam webrtc browser calls meetings meet zoom share live stream link viewers always allow ask every time engine";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Browser(usize),
    Share(usize),
    Always(usize),
}

pub struct CamWebrtcPanel {
    port: Box<dyn CamWebrtcPort>,
    fr: Frame<Act, ()>,
    view: CamWebrtcView,
}

impl CamWebrtcPanel {
    pub fn new(port: Box<dyn CamWebrtcPort>) -> CamWebrtcPanel {
        let mut p = CamWebrtcPanel { view: CamWebrtcView::default(), port, fr: Frame::new() };
        p.refresh();
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    fn refresh(&mut self) {
        self.view = self.port.view();
        self.fr.clamp_sel(self.view.rows.len());
    }

    fn act(&mut self, a: Act) {
        let (i, pick): (usize, fn(&crate::ports::CamWebrtcRow) -> &'static str) = match a {
            Act::Browser(i) => (i, |r| if r.browser { "browser_none" } else { "browser_calls" }),
            Act::Share(i) => (i, |r| if r.share { "share_off" } else { "share_on" }),
            Act::Always(i) => (i, |r| if r.always { "always_off" } else { "always_on" }),
        };
        let Some(r) = self.view.rows.get(i).cloned() else { return self.fr.fail("Nothing is chosen.") };
        let setting = pick(&r);
        match self.port.set(&r.id, setting) {
            Ok(said) => {
                self.port.audit("cameras.webrtc", &format!("{setting}: {}", r.name));
                self.fr.ok(said);
            }
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        y = ink.para(c, 0.0, y, w, "Choose which camera the Browser uses for calls and meetings, and whether a camera is shared as a live stream. Everything is off until you switch it on. A page or a viewer never sees a picture until the camera card is allowed, unless you chose Always allow for that camera.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        for note in [self.view.engine_note.clone(), self.view.sender_note.clone()].into_iter().flatten() {
            y = ink.para(c, 0.0, y, w, &note, TypeRole::Small, Tone::Muted, TextStyle::Bold);
        }
        if let Some(l) = self.view.link.clone() {
            y = ink.para(c, 0.0, y, w, &format!("Live stream link: {l} ({} viewer(s))", self.view.viewers), TypeRole::Small, Tone::Text, TextStyle::Regular);
        }
        if self.view.rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No camera of yours is listed. Add one in the Cameras app or plug a webcam in.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, r) in self.view.rows.clone().iter().enumerate() {
            y = ink.section(c, 0.0, y, w, &r.name);
            y = ink.para(c, 0.0, y, w, &r.state, TypeRole::Small, if r.browser || r.share { Tone::Text } else { Tone::Muted }, TextStyle::Regular);
            let mut b = vec![(if r.browser { format!("Stop using {} for Browser calls", r.name) } else { format!("Use {} for Browser calls", r.name) }, self.fr.reg(Act::Browser(i)), !r.browser)];
            if r.may_share {
                b.push((if r.share { format!("Stop sharing {}", r.name) } else { format!("Share {} as live stream", r.name) }, self.fr.reg(Act::Share(i)), !r.share));
            }
            b.push((if r.always { format!("Ask every time for {}", r.name) } else { format!("Always allow {}", r.name) }, self.fr.reg(Act::Always(i)), false));
            y = ink.buttons(c, 0.0, y, w, &b);
        }
        y
    }

    fn lines(&self) -> String {
        let mut lines: Vec<String> = self
            .view
            .rows
            .iter()
            .map(|r| {
                let mut parts = Vec::new();
                if r.browser {
                    parts.push("Browser calls");
                }
                if r.share {
                    parts.push("sharing on");
                }
                if r.always {
                    parts.push("always allowed");
                }
                format!("{}: {}", r.name, if parts.is_empty() { "off".to_string() } else { parts.join(", ") })
            })
            .collect();
        let notes: Vec<String> = [self.view.engine_note.clone(), self.view.sender_note.clone()].into_iter().flatten().collect();
        if !notes.is_empty() {
            lines.push(format!("{}.", notes.join(". ")));
        }
        lines.join("\n")
    }
}

impl SettingsPanel for CamWebrtcPanel {
    fn id(&self) -> &'static str {
        "cameras"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["webcam", "webrtc"]
    }
    fn title(&self) -> String {
        "Cameras".into()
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
        "CamWebrtcPort"
    }
    fn summary(&self) -> Option<String> {
        let v = self.port.view();
        Some(match v.rows.iter().find(|r| r.browser) {
            Some(r) => format!("{} for the Browser's calls", r.name),
            None => "no camera chosen for the Browser's calls".to_string(),
        })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "camera_webrtc_status" => {
                self.refresh();
                if self.view.rows.is_empty() {
                    return Ok("No camera of yours is listed for WebRTC.".into());
                }
                Ok(self.lines())
            }
            other => Err(format!("this page has no tool {other}; changing a choice goes through the core's own tool and its card")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("camera_webrtc_status", "Say which camera the Browser's calls use and which cameras are shared as a live stream. Changes nothing.", r#"{"type":"object","properties":{}}"#, false)]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Tick => self.refresh(),
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(..) | Got::Browse | Got::Nothing => {}
            Got::Key(k) => self.fr.scroll_key(k),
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
