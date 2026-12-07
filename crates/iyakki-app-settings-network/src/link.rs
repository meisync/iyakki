//! Settings -> Link as a `SettingsPanel` (deep link `tab:link`, administrators, not in cloud mode): the live look at the connection in use (the adapter, the
//! network, the signal line, the address, the gateway), the check that finds out whether the network asks for a sign-in (a hotel or cafe) and opens that page in
//! the Browser, and the choice of the Wi-Fi adapter that scans and joins when there are two or more. This page changes no connection: choosing the adapter
//! only says which one the Network page scans and joins with, so it needs no question and no Revert.
//!
//! Keys: `v` the next Wi-Fi adapter, `o` open the sign-in page, Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::Ink;
use iyakki_settings_panel::cards::Ink as SInk;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::kit::{Frame, Got};
use crate::ports::{LinkFacts, LinkPort};
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "link cable usb ethernet direct connection thunderbolt signal sign in captive portal hotel cafe adapter gateway";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    NextAdapter,
    SignIn,
}

pub struct LinkPanel {
    port: Box<dyn LinkPort>,
    fr: Frame<Act, ()>,
    facts: LinkFacts,
    t0: Option<u64>,
}

impl LinkPanel {
    pub fn new(port: Box<dyn LinkPort>) -> LinkPanel {
        let facts = port.facts();
        LinkPanel { port, fr: Frame::new(), facts, t0: None }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    fn act(&mut self, a: Act) {
        if !self.port.is_admin() {
            return self.fr.fail("Only an administrator can change the network.");
        }
        match a {
            Act::NextAdapter => {
                let all = self.port.wifi_adapters();
                if all.len() < 2 {
                    return self.fr.fail("This computer has one Wi-Fi adapter (or none): there is nothing to switch.");
                }
                let cur = self.port.wifi_adapter();
                let next = all.iter().position(|x| Some(x) == cur.as_ref()).map_or(0, |i| (i + 1) % all.len());
                match self.port.use_wifi_adapter(&all[next]) {
                    Ok(m) => {
                        self.port.audit("settings.network.wifi_adapter", &all[next]);
                        self.fr.ok(m)
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::SignIn => match self.facts.sign_in_url.clone().filter(|u| u.starts_with("http://") || u.starts_with("https://")) {
                Some(u) => match self.port.open_sign_in(&u) {
                    Ok(m) => {
                        // the shell is asked to open the Browser on the sign-in address in a new tab (F-SDK-2473)
                        self.fr.request(Open::App("browser".into(), format!("newtab:{u}")));
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                },
                None => self.fr.fail("This network has not asked for a sign-in (or no check address is set up)."),
            },
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let f = self.facts.clone();
        let sink = SInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        let head = match (&f.adapter, f.kind) {
            (Some(a), Some(k)) => match &f.ssid {
                Some(s) => format!("{} {s} on {a}", k.word()),
                None => format!("{} {a}", k.word()),
            },
            _ => "No connection is in use right now.".to_string(),
        };
        let mut rows = vec![SRow::new(&head, "", Control::Value(String::new()), 0)];
        for (label, v) in [("Signal", f.line.clone()), ("Address", f.ipv4.clone()), ("Gateway", f.gateway.clone()), ("Speed", f.speed.map(|s| format!("{s} Mb/s")))] {
            if let Some(v) = v {
                rows.push(SRow::new(label, "", Control::Value(v), 0));
            }
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("The connection in use", rows));
        let sign = self.fr.reg(Act::SignIn);
        let mut grp = vec![SRow::new("Open the sign-in page", f.check.words(), Control::Chevron, sign)];
        let adapters = self.port.wifi_adapters();
        if adapters.len() > 1 {
            let chosen = self.port.wifi_adapter().unwrap_or_else(|| adapters[0].clone());
            let next = self.fr.reg(Act::NextAdapter);
            grp.push(SRow::new("Wi-Fi adapter", "Scanning and joining use it. Touch to use the next one.", Control::Choice(chosen), next));
        }
        rows::draw(sink, c, 0.0, y, w, &Group::new("Sign-in and adapter", grp))
    }
}

impl SettingsPanel for LinkPanel {
    fn id(&self) -> &'static str {
        "link"
    }
    fn title(&self) -> String {
        "Link".into()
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
        Gate { admin_only: true, hidden_in_cloud: true }
    }
    fn port(&self) -> &'static str {
        "LinkPort"
    }
    fn summary(&self) -> Option<String> {
        let f = self.port.facts();
        Some(match (f.adapter, f.ssid) {
            (Some(a), Some(s)) => format!("{s} on {a}"),
            (Some(a), None) => a,
            _ => "no connection".into(),
        })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("wifi_status", "The Wi-Fi adapter, the network it is joined to and the saved networks (never a password). Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("wifi_adapter_set", "Choose which Wi-Fi adapter scans and joins when there are two or more. It changes no connection.", r#"{"type":"object","properties":{"adapter":{"type":"string"}},"required":["adapter"]}"#, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the connection in use as the page shows it (never a password), and the Wi-Fi adapter chosen by its name through the port call and the audit
    /// line of the `v` key; the one it already has changes and audits nothing. A choice changes no connection, so it needs no question.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "wifi_status" => {
                let f = self.port.facts();
                let mut out = vec![match (&f.adapter, f.kind) {
                    (Some(a), Some(k)) => match &f.ssid {
                        Some(s) => format!("The connection in use: {} {s} on {a}.", k.word()),
                        None => format!("The connection in use: {} {a}.", k.word()),
                    },
                    _ => "No connection is in use right now.".to_string(),
                }];
                for (label, v) in [("Signal", f.line.clone()), ("Address", f.ipv4.clone()), ("Gateway", f.gateway.clone()), ("Speed", f.speed.map(|s| format!("{s} Mb/s")))] {
                    out.extend(v.map(|v| format!("{label}: {v}")));
                }
                let all = self.port.wifi_adapters();
                out.push(format!("Wi-Fi adapters: {}; the one that scans and joins: {}.", if all.is_empty() { "none".to_string() } else { all.join(", ") }, self.port.wifi_adapter().unwrap_or_else(|| "none".into())));
                Ok(out.join("\n"))
            }
            "wifi_adapter_set" => {
                if !self.port.is_admin() {
                    return Err("Only an administrator can change the network.".into());
                }
                let name = Args::parse(args_json)?.str("adapter").ok_or("Say the adapter's name (see wifi_status).")?.trim().to_string();
                let all = self.port.wifi_adapters();
                if all.len() < 2 {
                    return Err("This computer has one Wi-Fi adapter (or none): there is nothing to switch.".into());
                }
                if !all.contains(&name) {
                    return Err(format!("There is no Wi-Fi adapter {name}. The adapters are {}.", all.join(", ")));
                }
                if self.port.wifi_adapter().as_deref() == Some(name.as_str()) {
                    return Ok(format!("The Wi-Fi adapter {name} is already the one in use."));
                }
                let said = self.port.use_wifi_adapter(&name)?;
                self.port.audit("settings.network.wifi_adapter", &name);
                self.facts = self.port.facts();
                Ok(said)
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Act(a) => self.act(a),
            Got::Tick => {
                let t0 = *self.t0.get_or_insert(cx.now_ms);
                self.port.tick(cx.now_ms.saturating_sub(t0) / 1000);
                self.facts = self.port.facts();
            }
            Got::Key(k) => match k {
                UiKey::Char('v') => self.act(Act::NextAdapter),
                UiKey::Char('o') => self.act(Act::SignIn),
                other => self.fr.scroll_key(other),
            },
            Got::Confirmed(_) | Got::Submitted(..) | Got::Browse | Got::Nothing => {}
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.facts = self.port.facts();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
