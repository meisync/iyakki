//! Settings -> Time as a `SettingsPanel` (deep link `tab:time`): the zone, the 12/24-hour clock, seconds and network time. The zone and the network time are the
//! machine's (administrators; every change is audited as `settings.time`); the 12/24-hour choice and seconds are each person's own. Asking the time server
//! runs in the background and is read on the heartbeat. Keys as before: `z` zone, `a` detect on/off, `d` detect now, `u` the machine's own zone, `h` 12/24
//! hour, `s` seconds, `n` network time, `c` server, `y` ask now, `b` set the clock back to the network time, `r` read again.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::listview::Item;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{Ink as SInk, Tone as STone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::TimePort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "time clock date zone timezone time zone hour 12 24 seconds ntp network time server sync set clock wrong detect automatically daylight";

const A_FORM: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Zone,
    Auto,
    Detect,
    Machine,
    Hour,
    Seconds,
    Ntp,
    Server,
    Ask,
    SetBack,
}

const KEYS: [(char, Act); 10] = [('z', Act::Zone), ('a', Act::Auto), ('d', Act::Detect), ('u', Act::Machine), ('h', Act::Hour), ('s', Act::Seconds), ('n', Act::Ntp), ('c', Act::Server), ('y', Act::Ask), ('b', Act::SetBack)];

pub struct TimePanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn TimePort>,
    status: Option<(bool, String)>,
    /// How the last "Detect now" ended (one short line), shown under the row until the next one starts.
    last_detect: Option<String>,
}

impl TimePanel {
    pub fn new(port: Box<dyn TimePort>) -> TimePanel {
        TimePanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, last_detect: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
    /// F-SDK-524: the ids of the rows the open zone search list shows (empty when none is open).
    pub fn pick_rows(&self) -> Vec<String> {
        self.modals.pick_rows()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    /// The machine's time is for administrators, and not for a window on someone's computer.
    fn machine(&mut self) -> bool {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Time");
            self.say(false, "Only administrators can change this.");
            return false;
        }
        if !self.port.writable() {
            self.say(false, "This window follows the clock and time zone of the computer it runs on. They are changed on the IYAKKI system itself.");
            return false;
        }
        true
    }

    fn poll(&mut self) {
        if let Some(r) = self.port.detect_result() {
            let (ok, line) = match r {
                Ok((zone, source)) => (true, format!("Time zone set to {zone} (from {source}).")),
                Err(e) => (false, e),
            };
            self.last_detect = Some(line.clone());
            self.say(ok, line);
        }
        if let Some(r) = self.port.sync_result() {
            match r {
                Ok(m) => self.say(true, m),
                Err(e) => self.say(false, e),
            }
        }
    }

    fn changed(&mut self, r: Result<(), String>, what: &str) -> bool {
        match r {
            Ok(()) => {
                self.port.audit("settings.time", what);
                true
            }
            Err(e) => {
                self.say(false, e);
                false
            }
        }
    }

    fn detect(&mut self) -> Result<String, String> {
        if self.port.detecting() {
            return Ok("A lookup is already running.".into());
        }
        self.port.audit("settings.time.detect", "");
        self.last_detect = None;
        self.port.detect_zone().map(|_| "Looking up the time zone...".to_string())
    }

    fn detect_say(&mut self) {
        match self.detect() {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
    }

    /// The zones as the list shows them: a heading for each region, then its zones with their offset now; the current one has a check mark.
    fn zone_items(&self) -> Vec<Item> {
        let current = self.port.zone_current();
        let mut items = Vec::new();
        let mut region = String::new();
        let mut choices = self.port.zone_choices();
        choices.sort();
        for (name, offset) in choices {
            let r = name.split('/').next().unwrap_or("").to_string();
            if r != region {
                items.push(Item::new(&format!("#{r}"), &r).with_heading());
                region = r;
            }
            let detail = if name == current { format!("{offset}  \u{2713}") } else { offset };
            items.push(Item::new(&name, &name).with_detail(&detail));
        }
        items
    }

    fn open_zones(&self, m: &mut Modals<u8>) {
        let cur = self.port.zone_current();
        m.pick_items(0, "Choose zone", self.zone_items(), (!cur.is_empty()).then_some(cur.as_str()));
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        match a {
            Act::Hour => {
                let (h12, secs) = self.port.clock_face();
                self.port.set_clock_face(!h12, secs);
                self.say(true, if h12 { "24-hour clock." } else { "12-hour clock with AM and PM." });
            }
            Act::Seconds => {
                let (h12, secs) = self.port.clock_face();
                self.port.set_clock_face(h12, !secs);
                self.say(true, if secs { "The clock shows hours and minutes." } else { "The clock shows seconds too." });
            }
            _ if !self.machine() => {}
            Act::Zone => self.open_zones(m),
            Act::Machine => {
                let r = self.port.use_machine_zone();
                if self.changed(r, "zone=default") {
                    self.say(true, "Using the time zone the machine itself has (UTC when it has none).");
                }
            }
            Act::Auto => {
                let on = !self.port.zone_auto();
                let r = self.port.set_zone_auto(on);
                if self.changed(r, if on { "zone=auto" } else { "zone=fixed" }) {
                    if on {
                        self.detect_say();
                    } else {
                        self.say(true, "The time zone stays as it is now; choose another one with Time zone.");
                    }
                }
            }
            Act::Detect => {
                if !self.port.zone_auto() {
                    self.say(false, "Switch on Detect automatically first: it asks an internet service which zone this network's public IP address is in.");
                } else {
                    self.detect_say();
                }
            }
            Act::Ntp => {
                let off = !self.port.no_ntp();
                let r = self.port.set_ntp_off(off);
                if self.changed(r, if off { "ntp=off" } else { "ntp=on" }) {
                    self.say(true, if off { "The clock is no longer set from the network." } else { "The clock is set from the network when it is online." });
                }
            }
            Act::Server => m.open_form(1, ModalForm::new(A_FORM, "Time server").text("Host name (empty = time.cloudflare.com, then pool.ntp.org)", &self.port.ntp_server(), "for example ntp.example.org")),
            Act::Ask | Act::SetBack => {
                let back = a == Act::SetBack;
                self.port.audit("settings.time.sync", if back { "allow back" } else { "" });
                match self.port.sync(back) {
                    Ok(()) => self.say(true, "Asking the time server..."),
                    Err(e) => self.say(false, e),
                }
            }
        }
    }

    fn submit(&mut self, kind: u8, f: &ModalForm) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only administrators can change this.".into());
        }
        let text = f.value(0).trim().to_string();
        if kind == 0 { self.set_zone_named(&text) } else { self.set_server_named(&text) }
    }

    /// The zone by its name or part of it (the form and the tool `time_set` both come here, so a key and a tool cannot drift apart).
    fn set_zone_named(&mut self, text: &str) -> Result<String, String> {
        let names = self.port.zone_names();
        let low = text.to_lowercase();
        let Some(zone) = names.iter().find(|n| n.to_lowercase() == low).cloned() else {
            let near: Vec<&String> = names.iter().filter(|n| !low.is_empty() && n.to_lowercase().contains(&low)).take(6).collect();
            return Err(if near.is_empty() { "No time zone has that name. Try the form Europe/Berlin.".to_string() } else { format!("Which one? {}", near.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")) });
        };
        // a zone chosen by hand is fixed: automatic detection stops
        self.port.set_zone(&zone)?;
        self.port.audit("settings.time", &format!("zone={zone}"));
        Ok(format!("Time zone: {zone} (fixed)."))
    }

    /// The time server by its host name (empty = the usual ones); the form and the tool `time_set` both come here.
    fn set_server_named(&mut self, text: &str) -> Result<String, String> {
        if !text.is_empty() && !self.port.valid_server(text) {
            return Err("Use a host name or address: letters, digits, '.' and '-'.".into());
        }
        self.port.set_server(text)?;
        self.port.audit("settings.time", "ntp server");
        Ok(if text.is_empty() { "Using the usual time servers.".to_string() } else { format!("Time server: {text}.") })
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let sink = SInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        if let Some(b) = self.port.syncing() {
            y = ink.para(c, 0.0, y, w, &format!("{b}..."), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        if !self.port.writable() {
            y = ink.para(c, 0.0, y, w, "This window follows the clock and time zone of the computer it runs on. You can only change how the clock looks.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let facts: Vec<SRow> = self
            .port
            .rows()
            .into_iter()
            .map(|r| {
                let row = if r.label.is_empty() { SRow::new(&r.value, "", Control::Value(String::new()), 0) } else { SRow::new(&r.label, &r.value, Control::Value(String::new()), 0) };
                if r.warn { row.tone(STone::Warn) } else { row }
            })
            .collect();
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Date and time", facts));
        let (hour12, seconds) = self.port.clock_face();
        // while a lookup runs the row says so and does nothing; afterwards it keeps the one line the lookup ended in
        let detect_row = if self.port.detecting() {
            SRow::new("Detect now", "Looking up...", Control::Value("Looking up...".into()), 0)
        } else {
            SRow::new("Detect now", self.last_detect.as_deref().unwrap_or(""), Control::Chevron, acts.reg(Act::Detect))
        };
        let zone = vec![
            SRow::new("Choose zone", "Search the list.", Control::Chevron, acts.reg(Act::Zone)),
            SRow::new("Detect automatically", "From the public IP address.", Control::Switch(self.port.zone_auto()), acts.reg(Act::Auto)),
            detect_row,
            SRow::new("Machine's own zone", "Use the zone this computer already has.", Control::Chevron, acts.reg(Act::Machine)),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Time zone", zone));
        let clock = vec![
            SRow::new("12/24 hour", "How your clock shows the hours.", Control::Choice(if hour12 { "12-hour" } else { "24-hour" }.into()), acts.reg(Act::Hour)),
            SRow::new("Seconds", "Show the seconds on your clock.", Control::Switch(seconds), acts.reg(Act::Seconds)),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Your clock", clock));
        let server = self.port.ntp_server();
        let net = vec![
            SRow::new("Network time", "Keeps the clock right.", Control::Switch(!self.port.no_ntp()), acts.reg(Act::Ntp)),
            SRow::new("Time server", "", Control::Choice(if server.is_empty() { "automatic".to_string() } else { server }), acts.reg(Act::Server)),
            SRow::new("Ask server now", "Ask once and set the clock.", Control::Chevron, acts.reg(Act::Ask)),
            SRow::new("Set the clock to the network time", "Even if it goes back by more than a few seconds.", Control::Chevron, acts.reg(Act::SetBack)),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Network time", net));
        y
    }
}

impl SettingsPanel for TimePanel {
    fn id(&self) -> &'static str {
        "time"
    }
    fn title(&self) -> String {
        "Time".into()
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
        "TimePort"
    }
    fn summary(&self) -> Option<String> {
        self.st.port.rows().into_iter().find(|r| r.label == "Time zone").map(|r| format!("Time zone: {}", r.value))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("time_status", "Say the time zone, network time and server. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("time_set", "Change the time zone, network time or the time server (administrators).", r#"{"type":"object","properties":{"zone":{"type":"string"},"no_ntp":{"type":"boolean"},"ntp_server":{"type":"string"}}}"#, true),
            ToolSpec::new("timezone_detect", "Look the time zone up from this network's public IP address (administrators); also switches Detect automatically on. Asks first; it contacts an internet service.", r#"{"type":"object","properties":{}}"#, true),
            ToolSpec::new("clock_face_set", "Change the person's own 12-hour clock and seconds.", r#"{"type":"object","properties":{"hour12":{"type":"boolean"},"seconds":{"type":"boolean"}}}"#, true),
        ]
    }

    /// F-SDK-2900: this page runs its three tools. To remove: delete this method and `run_tool`; the host then does not offer them.
    fn runs_tools(&self) -> bool {
        true
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "time_status" => {
                let rows: Vec<String> = self.st.port.rows().iter().map(|r| format!("{}: {}", r.label, r.value)).collect();
                Ok(rows.join("; ") + ".")
            }
            "time_set" => {
                let a = Args::parse(args_json)?;
                if !a.has("zone") && !a.has("no_ntp") && !a.has("ntp_server") {
                    return Err("Say what to change: zone, no_ntp or ntp_server.".into());
                }
                // the machine's time is for administrators and for a machine that can be changed: the same check as the keys
                if !self.st.machine() {
                    return Err(self.st.status.take().map(|(_, t)| t).unwrap_or_default());
                }
                let mut said = Vec::new();
                if let Some(z) = a.str("zone") {
                    said.push(self.st.set_zone_named(z.trim())?);
                }
                if let Some(off) = a.bool("no_ntp") {
                    if off != self.st.port.no_ntp() {
                        let r = self.st.port.set_ntp_off(off);
                        self.st.changed(r.clone(), if off { "ntp=off" } else { "ntp=on" });
                        r?;
                    }
                    said.push(if off { "The clock is no longer set from the network.".to_string() } else { "The clock is set from the network when it is online.".to_string() });
                }
                if let Some(s) = a.str("ntp_server") {
                    said.push(self.st.set_server_named(s.trim())?);
                }
                Ok(said.join(" "))
            }
            "timezone_detect" => {
                if !self.st.machine() {
                    return Err(self.st.status.take().map(|(_, t)| t).unwrap_or_default());
                }
                // a zone is only applied while Detect automatically is on, so the tool switches it on (audited like the switch)
                if !self.st.port.zone_auto() {
                    let r = self.st.port.set_zone_auto(true);
                    self.st.changed(r.clone(), "zone=auto");
                    r?;
                }
                self.st.detect()
            }
            "clock_face_set" => {
                // each person's own clock face: not a machine change, so no administrator check and no machine audit (as the keys)
                let a = Args::parse(args_json)?;
                if !a.has("hour12") && !a.has("seconds") {
                    return Err("Say what to change: hour12 or seconds.".into());
                }
                let (h12, secs) = self.st.port.clock_face();
                self.st.port.set_clock_face(a.bool("hour12").unwrap_or(h12), a.bool("seconds").unwrap_or(secs));
                Ok("Saved.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.st.poll();
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, f) => {
                    match self.st.submit(k, &f) {
                        Ok(m) => self.st.say(true, m),
                        Err(e) => self.modals.reopen(k, f, &e),
                    }
                }
                // a region heading is not a zone: the list stays open
                Out::Picked(_, id) if id.starts_with('#') => self.st.open_zones(&mut self.modals),
                Out::Picked(_, zone) => match self.st.set_zone_named(&zone) {
                    Ok(m) => self.st.say(true, m),
                    Err(e) => self.st.say(false, e),
                },
                Out::Yes(_) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('r')) => self.st.say(true, "Read again."),
            UiEvent::Key(UiKey::Char(ch)) => {
                if let Some((_, a)) = KEYS.iter().find(|(k, _)| k == ch) {
                    self.st.act(*a, &mut self.modals);
                }
            }
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}
