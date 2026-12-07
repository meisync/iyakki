//! The USB-C page as a `SettingsPanel` (deep link `tab:usbc`; reached from Developer mode): the check list for two computers joined by ONE cable (a
//! Thunderbolt 3/4 or USB4 cable between Thunderbolt/USB4 ports, or a host-to-host USB bridge cable; a plain USB-C cable between two PCs cannot carry a
//! network, and the page says so). Each step turns green or says in plain words what to do. The work is the port's: it runs the slow parts (the
//! one-second scan, the TLS hello, the 64 MiB speed check) on a worker, so the page never waits; the page looks again every few seconds by itself.
//!
//! Administrators only change anything (authorize, pair, speed check, the two switches); each of those is audited like the old page. The replug test
//! and copying the diagnostic text are for anyone. Keys: `r` check again, `z` authorize the waiting Thunderbolt device, `p` pair (type the code shown on
//! the other computer, Enter), `s` speed check, `w` replug test, `c` copy the diagnostic text, `f` fixed private pair on or off, `m` allow more on direct
//! links on or off, `u` back to Developer mode, Esc leaves, Up and Down scroll.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control as CControl, Group, Row as SRow};
use crate::ports::{CheckState, UsbAction, UsbJob, UsbcPort};
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "usb-c usbc thunderbolt usb4 cable direct link two computers one cable speed pair replug authorize bridge";

const A_SCROLL: u32 = 100;
const A_FORM: u32 = 2000;
const A_DYN: u32 = 3000;
/// How often the check list looks again by itself while the page is open (milliseconds).
const REFRESH_MS: u64 = 3000;

#[derive(Clone, Copy, Debug)]
enum Act {
    Check,
    Authorize,
    Pair,
    Speed,
    Watch,
    Copy,
    Fixed,
    More,
    Back,
}

pub struct UsbcPanel {
    port: Box<dyn UsbcPort>,
    scroll: Option<ScrollArea>,
    acts: Vec<Act>,
    code: Option<ModalForm>,
    status: Option<(bool, String)>,
    open: Option<Open>,
    last_check: Option<u64>,
}

impl UsbcPanel {
    pub fn new(port: Box<dyn UsbcPort>) -> UsbcPanel {
        UsbcPanel { port, scroll: Some(ScrollArea::new(A_SCROLL)), acts: Vec::new(), code: None, status: None, open: None, last_check: None }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.status.as_ref()
    }

    /// The pairing code form is open.
    pub fn code_open(&self) -> bool {
        self.code.is_some()
    }

    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn admin_only(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.say(false, "Only an administrator can change anything on the cable.");
        false
    }

    /// A change of the cable is for administrators; the refusal says so in words.
    fn need_admin(&self) -> Result<(), String> {
        if self.port.is_admin() {
            Ok(())
        } else {
            Err("Only an administrator can change anything on the cable.".into())
        }
    }

    /// Start a job for the assistant: refused in words while another runs; the audit line goes first, as the button's does.
    fn start_job(&self, job: UsbJob, audit: Option<(&str, &str)>, said: &str) -> Result<String, String> {
        if let Some(w) = self.port.running() {
            return Err(format!("Another job is still running: {w}. Try again when it is done."));
        }
        if let Some((a, d)) = audit {
            self.port.audit(a, d);
        }
        self.port.start(&job);
        Ok(said.to_string())
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Check => self.port.start(&UsbJob::Check),
            Act::Authorize => {
                if self.admin_only() {
                    self.port.audit("directlink.authorize", "approve the Thunderbolt device on the cable");
                    self.port.start(&UsbJob::Authorize);
                }
            }
            Act::Pair => {
                if self.admin_only() {
                    self.code = Some(ModalForm::new(A_FORM, "Pair over the cable").with_note("Type the code shown on the other computer, then Save. Esc cancels.").with_submit("Pair").text("Pairing code from the other computer", "", "the code on the other screen").required());
                }
            }
            Act::Speed => {
                if self.admin_only() {
                    self.port.start(&UsbJob::Speed);
                }
            }
            Act::Watch => self.port.start(&UsbJob::Watch),
            Act::Copy => match self.port.diagnostic() {
                Some(t) => {
                    self.port.copy(&t);
                    self.say(true, "The diagnostic text is copied (no keys, no pairing codes in it).");
                }
                None => self.say(false, "Nothing to copy yet: the first check is still running."),
            },
            Act::Fixed | Act::More => {
                if !self.admin_only() {
                    return;
                }
                let mut c = self.port.config();
                if matches!(a, Act::Fixed) {
                    c.fixed_pair = !c.fixed_pair;
                } else {
                    c.allow_more = !c.allow_more;
                }
                match self.port.save_config(&c) {
                    Ok(()) => {
                        self.port.audit("directlink.config", &format!("fixed pair {}, allow more {}", c.fixed_pair, c.allow_more));
                        let m = if matches!(a, Act::Fixed) {
                            format!("Fixed private addresses 10.77.0.1 / 10.77.0.2 on the cable: {}.", if c.fixed_pair { "on" } else { "off" })
                        } else if c.allow_more {
                            "Everything is now let in on direct links (the cable). Switch it off again when you are done.".to_string()
                        } else {
                            "Direct links let in developer mode, the peer beacon and ping only.".to_string()
                        };
                        self.say(true, m);
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Back => self.open = Some(Open::Tab("developer".into())),
        }
    }

    fn reg(&mut self, a: Act) -> u32 {
        self.acts.push(a);
        A_DYN + (self.acts.len() as u32 - 1)
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let ci = CInk { th: ink.th, m: ink.m };
        let report = self.port.report();
        let running = self.port.running();
        let note = self.port.note();
        let cfg = self.port.config();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Join two IYAKKI computers with one Thunderbolt 3, Thunderbolt 4 or USB4 cable: no Wi-Fi and no Ethernet. A plain USB-C cable between two PCs cannot work.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        let last = report.as_ref().map(|r| r.last.clone()).unwrap_or_else(|| "Looking at the cable...".into());
        let green = report.as_ref().is_some_and(|r| r.all_green());
        let mut head = vec![SRow::new("Check again", &format!("Last result: {last}"), CControl::Chevron, self.reg(Act::Check)).tone(if green { CTone::Good } else { CTone::Muted })];
        if let Some(r) = running {
            head.push(SRow::new("Working", &r, CControl::Value(String::new()), 0).tone(CTone::Warn));
        }
        if let Some((ok, t)) = note {
            head.push(SRow::new("Answer", &t, CControl::Value(String::new()), 0).tone(if ok { CTone::Good } else { CTone::Bad }));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("The cable", head));
        if let Some(report) = &report {
            for ch in &report.checks {
                let (word, tone) = match ch.state {
                    CheckState::Pass => ("Ready", CTone::Good),
                    CheckState::Fail => ("Needs attention", CTone::Bad),
                    CheckState::Wait => ("Waiting", CTone::Muted),
                };
                let button = ch.action.map(|a| {
                    let (label, act) = match a {
                        UsbAction::Authorize => ("Authorize", Act::Authorize),
                        UsbAction::Pair => ("Pair", Act::Pair),
                        UsbAction::Speed => ("Speed", Act::Speed),
                        UsbAction::Watch => ("Replug test", Act::Watch),
                    };
                    (label.to_string(), self.reg(act), true)
                });
                let spec = CardSpec { name: ch.title.clone(), badges: Vec::new(), state: format!("{word}. {}", ch.text), tone, switch: None, body: 0, buttons: button.into_iter().collect(), menu: 0, menu_items: Vec::new(), menu_open: false, expanded: false, focused: false, details: Vec::new(), progress: None };
                y = cards::draw(ci, c, 0.0, y, w, &spec);
            }
        }
        let mut rs = vec![SRow::new("Link", "", CControl::Value(report.as_ref().and_then(|r| r.link.clone()).unwrap_or_else(|| "No interface for the cable yet.".into())), 0).tone(CTone::Text)];
        rs.push(SRow::new("Fixed private addresses", "Give each computer a fixed address on the cable.", CControl::Switch(cfg.fixed_pair), self.reg(Act::Fixed)));
        rs.push(SRow::new("Allow more than developer mode and ping on the cable", "Off is safer: only developer mode and ping cross the cable.", CControl::Switch(cfg.allow_more), self.reg(Act::More)).tone(if cfg.allow_more { CTone::Bad } else { CTone::Muted }));
        if let Some(r) = report.as_ref().filter(|r| !r.speed_note.is_empty()) {
            rs.push(SRow::new("Speed", &r.speed_note, CControl::Value(String::new()), 0));
        }
        rs.push(SRow::new("Copy diagnostics", "", CControl::Chevron, self.reg(Act::Copy)));
        rs.push(SRow::new("Back", "", CControl::Chevron, self.reg(Act::Back)));
        rows::draw(ci, c, 0.0, y, w, &Group::new("Settings", rs))
    }
}

impl SettingsPanel for UsbcPanel {
    fn id(&self) -> &'static str {
        "usbc"
    }
    fn title(&self) -> String {
        "Connect over USB-C".into()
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
        // the old page lived inside Developer mode, which is for administrators; the hardware may be missing in a cloud tenant
        Gate { admin_only: true, hidden_in_cloud: true }
    }
    fn port(&self) -> &'static str {
        "UsbcPort"
    }
    fn summary(&self) -> Option<String> {
        self.port.report().map(|r| r.last)
    }
    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        let on = r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#;
        vec![
            ToolSpec::new("usb_link_check", "Say the check list of the one-cable link to another computer (Settings, Developer mode, USB link): each step passes, fails or waits, with what to do when it fails, and the two switches. Changes nothing.", none, false),
            ToolSpec::new("usb_link_watch", "Start the Replug test of the one-cable link: the person unplugs the cable and plugs it back in while this computer's Thunderbolt/USB4 ports are watched, and the result shows on the page. Tell the person to start unplugging first. Changes nothing on the cable.", r#"{"type":"object","properties":{"seconds":{"type":"integer"}}}"#, false),
            ToolSpec::new("usb_link_authorize", "Approve the Thunderbolt device that waits for approval on the cable (administrators only). The person approves a card first.", none, true),
            ToolSpec::new("usb_link_speed", "Run the speed check of the one-cable link (administrators only; sends 64 MiB over the cable). The person approves a card first.", none, true),
            ToolSpec::new("usb_link_copy", "Copy the diagnostic text of the one-cable link to the clipboard (no keys, no pairing codes in it). The person approves a card first.", none, true),
            ToolSpec::new("usb_link_fixed_set", "Turn fixed private addresses 10.77.0.1 and 10.77.0.2 on the cable on or off (administrators only). The person approves a card first.", on, true),
            ToolSpec::new("usb_link_allow_more_set", "Let more than developer mode and ping through direct links on the cable, on or off (administrators only). Off by default. The person approves a card first.", on, true),
            ToolSpec::new("usb_link_pair", "Pairing with the other computer over the cable. The pairing code is typed on the page, never in chat, so this tool says where to type it and changes nothing.", none, false),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the page's checks and switches as chat tools. Same port calls, same administrator check, same audit lines as the buttons; a job that
    /// is still running is said so in words and nothing is started.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let onoff = |b: bool| if b { "on" } else { "off" };
        match tool {
            "usb_link_check" => {
                let cfg = self.port.config();
                let switches = format!("Fixed private addresses: {}. Allow more than developer mode and ping on the cable: {}.", onoff(cfg.fixed_pair), onoff(cfg.allow_more));
                let Some(r) = self.port.report() else {
                    return Ok(format!("The cable is not checked yet; the first check is still running. {switches}"));
                };
                let steps: Vec<String> = r
                    .checks
                    .iter()
                    .map(|c| {
                        let mark = match c.state {
                            CheckState::Pass => "[ok]",
                            CheckState::Fail => "[!]",
                            CheckState::Wait => "[..]",
                        };
                        format!("{mark} {}: {}", c.title, c.text)
                    })
                    .collect();
                let running = self.port.running().map(|w| format!(" Running now: {w}.")).unwrap_or_default();
                Ok(format!("Last result: {}. {}{} The link: {}. {switches}", r.last, steps.join(" "), running, r.link.as_deref().unwrap_or("no interface for the cable yet")))
            }
            "usb_link_watch" => self.start_job(UsbJob::Watch, None, "The replug test started. Unplug the cable, then plug it back in; the result shows on the page."),
            "usb_link_authorize" => {
                self.need_admin()?;
                let waits = self.port.report().is_some_and(|r| r.checks.iter().any(|c| matches!(c.action, Some(UsbAction::Authorize))));
                if !waits {
                    return Err("Nothing waits for your approval on the cable.".into());
                }
                self.start_job(UsbJob::Authorize, Some(("directlink.authorize", "approve the Thunderbolt device on the cable")), "The Thunderbolt device is approved; the check list shows the result.")
            }
            "usb_link_speed" => {
                self.need_admin()?;
                self.start_job(UsbJob::Speed, None, "The speed check started; the result shows on the page.")
            }
            "usb_link_copy" => match self.port.diagnostic() {
                Some(t) => {
                    self.port.copy(&t);
                    Ok("The diagnostic text is copied (no keys, no pairing codes in it).".into())
                }
                None => Err("Nothing to copy yet: the first check is still running.".into()),
            },
            "usb_link_fixed_set" | "usb_link_allow_more_set" => {
                self.need_admin()?;
                let on = Args::parse(args_json)?.bool("on").ok_or("Say on: true or false.")?;
                let fixed = tool == "usb_link_fixed_set";
                let mut c = self.port.config();
                let now = if fixed { c.fixed_pair } else { c.allow_more };
                if now == on {
                    return Ok(format!("{} are already {}.", if fixed { "Fixed private addresses" } else { "Allowing more on direct links" }, onoff(on)));
                }
                if fixed {
                    c.fixed_pair = on;
                } else {
                    c.allow_more = on;
                }
                self.port.save_config(&c)?;
                self.port.audit("directlink.config", &format!("fixed pair {}, allow more {}", c.fixed_pair, c.allow_more));
                Ok(if fixed {
                    format!("Fixed private addresses 10.77.0.1 / 10.77.0.2 on the cable: {}.", onoff(on))
                } else if on {
                    "Everything is now let in on direct links (the cable). Switch it off again when you are done.".to_string()
                } else {
                    "Direct links let in developer mode, the peer beacon and ping only.".to_string()
                })
            }
            "usb_link_pair" => Err("The pairing code is typed on the page, not in chat: open Connect over USB-C, choose Pair, then type the code shown on the other computer.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            let now = cx.now_ms;
            if self.last_check.is_none_or(|t| now.saturating_sub(t) >= REFRESH_MS) && self.port.running().is_none() {
                self.last_check = Some(now);
                self.port.start(&UsbJob::Check);
            }
            return Flow::Stay;
        }
        if let Some(mut f) = self.code.take() {
            let r = match ev {
                UiEvent::Key(k) => f.key(*k),
                UiEvent::Text(t) => f.text_in(t),
                UiEvent::Wheel(n) => {
                    f.wheel(*n);
                    iyakki_ui_sdk::modalform::FormEvent::None
                }
                UiEvent::Action(x) if f.owns(*x) => f.action(*x),
                _ => FormEvent::None,
            };
            match r {
                FormEvent::Submit => {
                    let code = f.value(0);
                    f.clear_secrets();
                    if self.admin_only() {
                        self.port.audit("directlink.pair", "pairing with the computer on the cable");
                        self.port.start(&UsbJob::Pair(code));
                    }
                }
                FormEvent::Cancel => f.clear_secrets(),
                _ => self.code = Some(f),
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char(c)) => {
                let a = match c {
                    'u' => Act::Back,
                    'r' => Act::Check,
                    'c' => Act::Copy,
                    'z' => Act::Authorize,
                    'p' => Act::Pair,
                    's' => Act::Speed,
                    'w' => Act::Watch,
                    'f' => Act::Fixed,
                    'm' => Act::More,
                    _ => return Flow::Stay,
                };
                self.act(a);
            }
            UiEvent::Key(k) => {
                if let Some(s) = self.scroll.as_mut() {
                    s.key(*k);
                }
            }
            UiEvent::Action(a) => {
                let a = *a;
                if self.scroll.as_ref().is_some_and(|s| s.owns(a)) {
                    if let Some(s) = self.scroll.as_mut() {
                        s.action(a);
                    }
                } else if a >= A_DYN {
                    if let Some(act) = self.acts.get((a - A_DYN) as usize).copied() {
                        self.act(act);
                    }
                }
            }
            other => {
                if let Some(s) = self.scroll.as_mut() {
                    s.event(other);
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
        self.acts.clear();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.scroll.take().unwrap_or_else(|| ScrollArea::new(A_SCROLL));
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.scroll = Some(sc);
        if let Some(f) = &self.code {
            f.draw(canvas, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
    }
}
