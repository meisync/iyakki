//! Settings -> Share internet as a `SettingsPanel` (deep link `tab:internetshare`, administrators, not in cloud mode): give the internet this computer has to
//! other devices through an Ethernet, USB or Thunderbolt / USB-C cable, a Wi-Fi hotspot or a phone over Bluetooth. The page lists what has the internet and
//! what can carry it, starts and stops the service, says who is connected, and keeps the hotspot's name, password, country, band and security and who may
//! start sharing through a cable.
//!
//! D-NETWORK-01: starting asks once with the warnings (everything they download counts as yours); stopping first says which shared connection it cuts and
//! how many devices lose the internet, asks, and for 30 seconds after offers a Revert button that starts the same sharing again.
//!
//! Keys: `u` and `d` choose the list, Up and Down choose a link, `s` or Enter start or stop, `+` and `-` the hours until it switches itself off, `o` devices
//! can reach each other, `l` devices can reach my network, `n` hotspot name and password, `c` country, `w` band, `e` security, `p` who may start, `r` revert,
//! Esc leaves.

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
use iyakki_settings_panel::cards::{Ink as SInk, Tone as STone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::guard::{Guard, REVERT_WINDOW_SECS};
use crate::kit::{Frame, Got, A_FORM};
use crate::shareports::{Choice, ShareRequest, SharePort, ShareState};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords` of the page's own section).
pub const KEYWORDS: &str = "share internet hotspot tether connection sharing access point cable usb ethernet thunderbolt clients devices isolation bluetooth phone";

const DEFAULT_HOURS: u8 = 4;
const MAX_HOURS: u8 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Up(usize),
    Down(usize),
    HoursMore,
    HoursLess,
    Isolate,
    Lan,
    Start,
    Stop,
    Hotspot,
    Country,
    Band,
    Security,
    Policy,
    Revert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormKind {
    Hotspot,
    Country,
}

/// What the question that is open will do when it is confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Start(ShareRequest),
    Stop,
}

pub struct SharePanel {
    port: Box<dyn SharePort>,
    fr: Frame<Act, FormKind>,
    ups: Vec<Choice>,
    downs: Vec<Choice>,
    status: crate::shareports::ShareStatus,
    asked: Option<Asked>,
    guard: Guard<ShareRequest>,
    col: usize,
    up_sel: usize,
    down_sel: usize,
    hours: u8,
    isolate: bool,
    allow_lan: bool,
    now: u64,
}

impl SharePanel {
    pub fn new(port: Box<dyn SharePort>) -> SharePanel {
        let (ups, downs, status) = (port.uplinks(), port.downs(), port.status());
        let mut p = SharePanel { port, fr: Frame::new(), ups, downs, status, asked: None, guard: Guard::new(), col: 1, up_sel: 0, down_sel: 0, hours: DEFAULT_HOURS, isolate: true, allow_lan: false, now: 0 };
        if let Some(r) = p.port.current().filter(|_| p.status.state == ShareState::On) {
            p.hours = r.hours;
            p.isolate = r.isolate;
            p.allow_lan = r.allow_lan;
        }
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn asking(&self) -> bool {
        self.fr.asking()
    }

    /// The title and the words of the open question.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }

    pub fn form(&self) -> Option<&ModalForm> {
        self.fr.form_ref()
    }

    /// Whole seconds left to press Revert, and what was changed.
    pub fn revert_left(&self) -> Option<(u64, String)> {
        self.guard.left(self.now).map(|(s, w)| (s, w.to_string()))
    }

    pub fn hours(&self) -> u8 {
        self.hours
    }

    fn refresh(&mut self) {
        self.ups = self.port.uplinks();
        self.downs = self.port.downs();
        self.status = self.port.status();
        self.up_sel = self.up_sel.min(self.ups.len().saturating_sub(1));
        self.down_sel = self.down_sel.min(self.downs.len().saturating_sub(1));
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail("Only an administrator can change sharing.");
        false
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Up(i) => {
                self.col = 0;
                self.up_sel = i.min(self.ups.len().saturating_sub(1));
                return;
            }
            Act::Down(i) => {
                self.col = 1;
                self.down_sel = i.min(self.downs.len().saturating_sub(1));
                return;
            }
            Act::Revert => return self.revert(),
            _ => {}
        }
        if !self.admin() {
            return;
        }
        match a {
            Act::HoursMore => self.hours = (self.hours + 1).min(MAX_HOURS),
            Act::HoursLess => self.hours = self.hours.saturating_sub(1).max(1),
            Act::Isolate => self.isolate = !self.isolate,
            Act::Lan => self.allow_lan = !self.allow_lan,
            Act::Start => self.start(),
            Act::Stop => self.stop(),
            Act::Hotspot => match self.port.hotspot() {
                Some(h) => {
                    let f = ModalForm::new(A_FORM, "Wi-Fi hotspot name and password")
                        .with_note("Phones and laptops join this network. The change applies the next time sharing starts; a running hotspot keeps its old name and password until then.")
                        .text("Network name", &h.ssid, "1 to 32 characters")
                        .secret("Password", "8 to 63 characters; leave empty to keep the current one");
                    self.fr.open_form(f, FormKind::Hotspot);
                }
                None => self.fr.fail("The hotspot's name and password cannot be read on this computer."),
            },
            Act::Country => match self.port.hotspot() {
                Some(h) => {
                    let f = ModalForm::new(A_FORM, "Hotspot country").with_note("The country sets the Wi-Fi channels and power the law allows there. Leave empty to use the card's own rules.").text("Country code", &h.country, "two capital letters, for example DE or US");
                    self.fr.open_form(f, FormKind::Country);
                }
                None => self.fr.fail("There is no hotspot on this computer."),
            },
            Act::Band => match self.port.hotspot() {
                Some(h) => {
                    let next = match h.band.as_str() {
                        "auto" => "2.4",
                        "2.4" => "5",
                        _ => "auto",
                    };
                    self.say(self.port.set_band(next));
                }
                None => self.fr.fail("There is no hotspot on this computer."),
            },
            Act::Security => match self.port.hotspot() {
                Some(h) => {
                    let next = match h.security.as_str() {
                        "wpa2" => "transition",
                        "transition" => "wpa3",
                        _ => "wpa2",
                    };
                    let r = self.port.set_security(next);
                    if r.is_ok() {
                        self.port.audit("settings.share.security", next);
                    }
                    self.say(r);
                }
                None => self.fr.fail("There is no hotspot on this computer."),
            },
            Act::Policy => {
                let r = self.port.cycle_wired_policy();
                if r.is_ok() {
                    self.port.audit("settings.share.policy", &self.port.wired_policy());
                }
                self.say(r);
            }
            Act::Up(_) | Act::Down(_) | Act::Revert => {}
        }
        self.refresh();
    }

    fn say(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.fail(e),
        }
    }

    fn start(&mut self) {
        if self.status.state == ShareState::On {
            return self.fr.fail("Sharing is already on. Stop it first to change what it shares.");
        }
        if !self.port.can_start() {
            return self.fr.fail("The policy does not let you start sharing.");
        }
        if !self.ups.iter().any(|u| u.usable) {
            return self.fr.fail("No connection has the internet to share.");
        }
        let Some(up) = self.ups.get(self.up_sel).cloned() else { return self.fr.fail("No connection has the internet to share.") };
        if !up.usable {
            return self.fr.fail(format!("{} cannot be used: {}", up.name, up.why));
        }
        let Some(down) = self.downs.get(self.down_sel).cloned() else { return self.fr.fail("There is no cable or hotspot to share through.") };
        if !down.usable {
            return self.fr.fail(format!("{} cannot be used: {}.", down.name, down.why));
        }
        let r = ShareRequest { uplink: up.name.clone(), via: down.name.clone(), hours: self.hours, isolate: self.isolate, allow_lan: self.allow_lan };
        let w = self.port.warnings(self.isolate, self.hours).join(" ");
        let msg = format!("{w} Share {} through {}?", up.name, down.name);
        self.asked = Some(Asked::Start(r));
        // it gives the person's internet to other devices: the question opens on Cancel, as the others of this area do
        self.fr.ask(Act::Start, "Share your internet?", &msg, "Start sharing", true);
    }

    fn stop(&mut self) {
        if self.status.state != ShareState::On {
            return self.fr.fail("Sharing is not on.");
        }
        if !self.port.may_stop() {
            return self.fr.fail("Only an administrator or the person who started sharing can stop it.");
        }
        let n = self.status.clients.len();
        let who = if n == 0 { "No device is connected now.".to_string() } else { format!("{n} connected device{} lose{} the internet: {}.", if n == 1 { "" } else { "s" }, if n == 1 { "s" } else { "" }, self.status.clients.join(", ")) };
        let msg = format!("This will cut the shared connection: {} through {}. {who} After it is applied you have {REVERT_WINDOW_SECS} seconds to press Revert, which starts the same sharing again.", self.status.uplink, self.status.downstream);
        self.asked = Some(Asked::Stop);
        self.fr.ask(Act::Stop, "Stop sharing the internet?", &msg, "Stop sharing", true);
    }

    fn confirmed(&mut self) {
        let Some(a) = self.asked.take() else { return };
        if !self.admin() {
            return;
        }
        match a {
            Asked::Start(r) => match self.port.start(&r) {
                Ok(m) => {
                    self.port.audit("settings.share", &format!("start {} -> {}, isolation {}, {} h", r.uplink, r.via, if r.isolate { "on" } else { "off" }, r.hours));
                    self.fr.ok(m);
                }
                Err(e) => self.fr.fail(format!("Could not start sharing: {e}")),
            },
            Asked::Stop => {
                let prev = self.port.current();
                let what = format!("stopped sharing {} through {}", self.status.uplink, self.status.downstream);
                match self.port.stop() {
                    Ok(m) => {
                        self.port.audit("settings.share", "stop");
                        match prev {
                            Some(p) => {
                                self.guard.begin(what, p);
                                self.guard.finished(true, self.now);
                            }
                            None => self.guard.clear(),
                        }
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(format!("Could not switch sharing off: {e}")),
                }
            }
        }
        self.refresh();
    }

    fn revert(&mut self) {
        let Some((what, req)) = self.guard.take(self.now) else { return self.fr.fail("There is nothing to revert any more.") };
        if !self.admin() {
            return;
        }
        match self.port.start(&req) {
            Ok(_) => {
                self.port.audit("settings.share.revert", &what);
                self.fr.ok(format!("Sharing {} through {} is starting again.", req.uplink, req.via));
            }
            Err(e) => self.fr.fail(format!("It could not be put back: {e}")),
        }
        self.refresh();
    }

    fn submit(&mut self, kind: FormKind, mut form: ModalForm) {
        if !self.port.is_admin() {
            form.clear_secrets();
            return self.fr.fail("Only an administrator can change sharing.");
        }
        let r = match kind {
            FormKind::Hotspot => {
                let pass = form.raw(1);
                form.clear_secrets();
                let r = self.port.set_hotspot(form.value(0).trim(), &pass);
                if r.is_ok() {
                    self.port.audit("settings.share.wifi", &format!("name {}; password {}", form.value(0).trim(), if pass.is_empty() { "kept" } else { "changed" }));
                }
                r
            }
            FormKind::Country => {
                let c = form.value(0);
                let r = self.port.set_country(&c);
                if r.is_ok() {
                    self.port.audit("settings.share.country", if c.trim().is_empty() { "none" } else { c.trim() });
                }
                r
            }
        };
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.refuse(kind, form, &e),
        }
        self.refresh();
    }

    fn tick(&mut self, now: u64) {
        self.now = now;
        if self.guard.expire(now) {
            self.fr.ok("The 30 seconds to revert are over; sharing stays off.");
        }
        self.refresh();
    }

    /// One choose-a-link group: a row per link, the chosen one says so, one that cannot be used says why.
    fn link_group(&mut self, title: &str, list: &[Choice], sel: usize, up: bool) -> Group {
        if list.is_empty() {
            return Group::new(title, vec![SRow::new(if up { "Nothing has the internet right now." } else { "No cable or hotspot to share through." }, "", Control::Value(String::new()), 0)]);
        }
        let rows = list
            .iter()
            .enumerate()
            .map(|(i, ch)| {
                let id = self.fr.reg(if up { Act::Up(i) } else { Act::Down(i) });
                let sub = if ch.usable { String::new() } else { format!("Cannot be used: {}", ch.why) };
                let r = SRow::new(&ch.label, &sub, if i == sel { Control::Value("Chosen".into()) } else { Control::Chevron }, if i == sel { 0 } else { id });
                if ch.usable { r } else { r.tone(STone::Warn) }
            })
            .collect();
        Group::new(title, rows)
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let st = self.status.clone();
        let sink = SInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some((secs, what)) = self.revert_left() {
            y = ink.para(c, 0.0, y, w, &format!("You {what}. You can start it again for {secs} more seconds."), TypeRole::Body, Tone::Warn, TextStyle::Bold);
            let id = self.fr.reg(Act::Revert);
            y = ink.buttons(c, 0.0, y, w, &[("Revert".to_string(), id, true)]);
        }
        let head = match st.state {
            ShareState::On => format!("Sharing is on: {} through {}.", st.uplink, st.downstream),
            ShareState::Off => "Sharing is off.".to_string(),
            ShareState::Failed => "Sharing failed.".to_string(),
        };
        let switch = self.fr.reg(if st.state == ShareState::On { Act::Stop } else { Act::Start });
        let mut rows = vec![SRow::new(&head, "", Control::Value(String::new()), 0).tone(if st.state == ShareState::On { STone::Good } else if st.state == ShareState::Failed { STone::Bad } else { STone::Muted })];
        if !st.note.is_empty() {
            rows.push(SRow::new(&st.note, "", Control::Value(String::new()), 0).tone(STone::Warn));
        }
        if st.state == ShareState::On {
            rows.push(SRow::new(&format!("{} device{} connected", st.clients.len(), if st.clients.len() == 1 { "" } else { "s" }), &format!("Network {} via {}.", st.subnet, st.gateway), Control::Value(String::new()), 0));
            for cl in &st.clients {
                rows.push(SRow::new(cl, "", Control::Value(String::new()), 0).tone(STone::Text));
            }
            rows.push(SRow::new(&format!("Received {} bytes, sent {} bytes.", st.rx_bytes, st.tx_bytes), &st.off_in.as_ref().map(|o| format!("Switches itself off in {o} if nobody uses it.")).unwrap_or_default(), Control::Value(String::new()), 0));
        }
        if !self.port.can_start() {
            rows.push(SRow::new("The policy does not let you start sharing.", "", Control::Value(String::new()), 0).tone(STone::Warn));
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Share the internet", rows).with_switch(st.state == ShareState::On, switch));
        let (ups, downs) = (self.ups.clone(), self.downs.clone());
        let g = self.link_group("Share the internet of", &ups, self.up_sel, true);
        y = rows::draw(sink, c, 0.0, y, w, &g);
        let g = self.link_group("Share it through", &downs, self.down_sel, false);
        y = rows::draw(sink, c, 0.0, y, w, &g);
        let (less, more, iso, lan, pol) = (self.fr.reg(Act::HoursLess), self.fr.reg(Act::HoursMore), self.fr.reg(Act::Isolate), self.fr.reg(Act::Lan), self.fr.reg(Act::Policy));
        let opts = vec![
            SRow::new("Turn off by itself after", "When nobody uses it.", Control::Number(format!("{} h", self.hours), less, more), 0),
            SRow::new("Devices can reach each other", "Off keeps each device apart.", Control::Switch(!self.isolate), iso),
            SRow::new("Devices can reach my network", "Off keeps them out of the local network.", Control::Switch(self.allow_lan), lan),
            SRow::new("Who may start sharing", "Through a cable.", Control::Choice(self.port.wired_policy()), pol),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Options", opts));
        let hs = self.port.hotspot();
        let (name, country, band, sec) = (self.fr.reg(Act::Hotspot), self.fr.reg(Act::Country), self.fr.reg(Act::Band), self.fr.reg(Act::Security));
        let (ssid, band_v, sec_v, country_v) = match &hs {
            Some(h) => (h.ssid.clone(), h.band.to_string(), h.security.to_string(), if h.country.is_empty() { "not set".to_string() } else { h.country.to_string() }),
            None => (String::new(), "-".into(), "-".into(), "-".into()),
        };
        let hot = vec![
            SRow::new("Name and password", &ssid, Control::Chevron, name),
            SRow::new("Country", "", Control::Choice(country_v), country),
            SRow::new("Band", "", Control::Choice(band_v), band),
            SRow::new("Security", "", Control::Choice(sec_v), sec),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Hotspot", hot));
        if let Some(l) = self.port.wifi_line() {
            y = ink.para(c, 0.0, y, w, &l, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        y
    }
}

impl SettingsPanel for SharePanel {
    fn id(&self) -> &'static str {
        "internetshare"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["share-internet", "sharing"]
    }
    fn title(&self) -> String {
        "Share internet".into()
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
        "SharePort"
    }
    fn summary(&self) -> Option<String> {
        let s = self.port.status();
        Some(match s.state {
            ShareState::On => format!("sharing {} through {}, {} device{}", s.uplink, s.downstream, s.clients.len(), if s.clients.len() == 1 { "" } else { "s" }),
            ShareState::Off => "off".into(),
            ShareState::Failed => "failed".into(),
        })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("internet_share_status", "Say whether this computer is sharing its internet with other devices, what it can share through and why something cannot be used. Changes nothing.", none, false),
            ToolSpec::new("hotspot_status", "The Wi-Fi hotspot's name, band, security and country (never the password). Changes nothing.", none, false),
            ToolSpec::new("internet_share_set", "Start or stop sharing this computer's internet. Starting shows the warnings; stopping names the shared connection it cuts and how many devices lose the internet; the page offers Revert for 30 seconds after a stop.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
            ToolSpec::new("hotspot_set", "Change the Wi-Fi hotspot's country, security (wpa2, transition or wpa3) or band; applies the next time sharing starts.", r#"{"type":"object","properties":{"country":{"type":"string"},"security":{"type":"string"},"band":{"type":"string"}}}"#, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the two readings. Starting and stopping cut or open a connection and go through the warnings and the Revert of this page, and the hotspot
    /// changes apply the next time sharing starts, so the core's own tools of the same names do those, said in words. The hotspot's password is never read.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "internet_share_status" => {
                let st = self.port.status();
                let mut out = vec![match st.state {
                    ShareState::On => format!("Sharing is on: {} through {}.", st.uplink, st.downstream),
                    ShareState::Off => "Sharing is off.".to_string(),
                    ShareState::Failed => "Sharing failed.".to_string(),
                }];
                if !st.note.is_empty() {
                    out.push(st.note.clone());
                }
                if st.state == ShareState::On {
                    out.push(format!("Network {} via {}. {} device{} connected.", st.subnet, st.gateway, st.clients.len(), if st.clients.len() == 1 { "" } else { "s" }));
                    out.extend(st.clients.iter().cloned());
                }
                let list = |v: Vec<Choice>| v.iter().map(|c| if c.usable { c.label.clone() } else { format!("{} ({})", c.label, c.why) }).collect::<Vec<_>>().join("; ");
                out.push(format!("Can share the internet of: {}. Through: {}.", list(self.port.uplinks()), list(self.port.downs())));
                if !self.port.can_start() {
                    out.push("The policy does not let you start sharing.".into());
                }
                Ok(out.join("\n"))
            }
            "hotspot_status" => Ok(match self.port.hotspot() {
                Some(h) => format!("Hotspot {}: band {}, security {}{}.", h.ssid, h.band, h.security, if h.country.is_empty() { String::new() } else { format!(", country {}", h.country) }),
                None => "This computer cannot host a Wi-Fi hotspot.".to_string(),
            }),
            "internet_share_set" | "hotspot_set" => Err("Starting or stopping goes through the warnings and the Revert of the Share internet page, and the hotspot changes apply at the next start, so the core's own tool of the same name does it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        match self.fr.route(ev) {
            Got::Leave => {
                self.guard.clear();
                return Flow::Back;
            }
            Got::Act(a) => self.act(a),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse => self.fr.fail("There is no file picker on this page."),
            Got::Tick => self.tick(cx.now_ms),
            Got::Key(k) => match k {
                UiKey::Up | UiKey::Down => {
                    let d = if k == UiKey::Up { -1 } else { 1 };
                    if self.col == 0 {
                        let n = self.ups.len();
                        self.up_sel = (self.up_sel as i64 + d).clamp(0, n.saturating_sub(1) as i64) as usize;
                    } else {
                        let n = self.downs.len();
                        self.down_sel = (self.down_sel as i64 + d).clamp(0, n.saturating_sub(1) as i64) as usize;
                    }
                }
                UiKey::Enter => self.act(if self.status.state == ShareState::On { Act::Stop } else { Act::Start }),
                UiKey::Char(c) => match c {
                    'u' => self.col = 0,
                    'd' => self.col = 1,
                    's' => self.act(if self.status.state == ShareState::On { Act::Stop } else { Act::Start }),
                    '+' | '=' => self.act(Act::HoursMore),
                    '-' => self.act(Act::HoursLess),
                    'o' => self.act(Act::Isolate),
                    'l' => self.act(Act::Lan),
                    'n' => self.act(Act::Hotspot),
                    'c' => self.act(Act::Country),
                    'w' => self.act(Act::Band),
                    'e' => self.act(Act::Security),
                    'p' => self.act(Act::Policy),
                    'r' => self.act(Act::Revert),
                    _ => {}
                },
                other => self.fr.scroll_key(other),
            },
            Got::Nothing => {}
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.now = cx.now_ms;
        self.refresh();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
