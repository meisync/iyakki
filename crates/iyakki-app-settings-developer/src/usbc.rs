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
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};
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
        let gap = ink.m.gap(Space::Md);
        let report = self.port.report();
        let running = self.port.running();
        let note = self.port.note();
        let cfg = self.port.config();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.section(c, 0.0, y, w, "Connect two computers with one cable");
        y = ink.para(c, 0.0, y, w, "Two IYAKKI computers joined by one cable, no Wi-Fi and no Ethernet. This works over a Thunderbolt 3, Thunderbolt 4 or USB4 cable between two Thunderbolt/USB4 ports (10 to 20 Gbit/s), or over a host-to-host USB bridge cable. A plain USB-C cable between two PCs cannot work: both ports are USB hosts.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        let id = self.reg(Act::Check);
        b.push(("Check again".into(), id, true));
        if let Some(a) = report.as_ref().and_then(|r| r.checks.iter().find_map(|c| c.action)) {
            let (label, act) = match a {
                UsbAction::Authorize => ("Authorize", Act::Authorize),
                UsbAction::Pair => ("Pair", Act::Pair),
                UsbAction::Speed => ("Speed", Act::Speed),
                UsbAction::Watch => ("Replug test", Act::Watch),
            };
            let id = self.reg(act);
            b.push((label.into(), id, true));
        }
        for (label, act) in [("Copy diagnostics", Act::Copy), ("Fixed addresses", Act::Fixed), ("Allow more", Act::More), ("Back", Act::Back)] {
            let id = self.reg(act);
            b.push((label.into(), id, false));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        let last = report.as_ref().map(|r| r.last.clone()).unwrap_or_else(|| "Looking at the cable...".into());
        let green = report.as_ref().is_some_and(|r| r.all_green());
        let id = self.reg(Act::Check);
        y = ink.tap(c, 0.0, y, w, &format!("Last result: {last} (tap to check again)"), if green { Tone::Good } else { Tone::Text }, id, None);
        if let Some(r) = running {
            y = ink.para(c, 0.0, y, w, &r, TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        if let Some((ok, t)) = note {
            y = ink.para(c, 0.0, y, w, &t, TypeRole::Small, if ok { Tone::Good } else { Tone::Bad }, TextStyle::Regular);
        }
        y += gap;
        let Some(report) = report else { return y };
        for ch in &report.checks {
            let (mark, tone) = match ch.state {
                CheckState::Pass => ("[ok]", Tone::Good),
                CheckState::Fail => ("[!]", Tone::Bad),
                CheckState::Wait => ("[..]", Tone::Muted),
            };
            let words = format!("{mark} {}: {}", ch.title, ch.text);
            match ch.action {
                Some(a) => {
                    let id = self.reg(match a {
                        UsbAction::Authorize => Act::Authorize,
                        UsbAction::Pair => Act::Pair,
                        UsbAction::Speed => Act::Speed,
                        UsbAction::Watch => Act::Watch,
                    });
                    y = ink.tap(c, 0.0, y, w, &words, tone, id, None);
                }
                None => y = ink.para(c, 0.0, y, w, &words, TypeRole::Small, tone, TextStyle::Regular),
            }
        }
        y = ink.section(c, 0.0, y, w, "The link");
        y = ink.para(c, 0.0, y, w, report.link.as_deref().unwrap_or("No interface for the cable yet."), TypeRole::Small, Tone::Text, TextStyle::Mono);
        let id = self.reg(Act::Fixed);
        y = ink.tap(c, 0.0, y, w, &format!("Fixed private addresses (tap or f): {}", if cfg.fixed_pair { "on" } else { "off" }), Tone::Muted, id, Some(cfg.fixed_pair));
        let id = self.reg(Act::More);
        y = ink.tap(c, 0.0, y, w, &format!("Allow more than developer mode and ping on the cable (tap or m): {}", if cfg.allow_more { "ON" } else { "off" }), if cfg.allow_more { Tone::Bad } else { Tone::Muted }, id, Some(cfg.allow_more));
        if !report.speed_note.is_empty() {
            y = ink.para(c, 0.0, y, w, &report.speed_note, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        y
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
        vec![
            ToolSpec::new("usb_link_check", "Run the check list of the one-cable link to another computer (Settings, Developer mode, USB link): each step passes, fails or waits, with what to do when it fails. Changes nothing.", none, false),
            ToolSpec::new("usb_link_watch", "The Replug test of the one-cable link: watch this computer's Thunderbolt/USB4 ports while the person unplugs the cable and plugs it back in, and say whether the port noticed it. Tell the person to start unplugging first. Changes nothing.", r#"{"type":"object","properties":{"seconds":{"type":"integer"}}}"#, false),
        ]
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
