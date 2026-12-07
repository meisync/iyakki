//! Settings, Displays: the connected displays, the size of each, which is the main one, where the others sit, mirror or extend, Identify, the
//! 15-second "Keep these settings?" that goes back by itself, the Screen features switch, the touch screens and the DDC/CI monitors. The page asks
//! through [`DisplaysPort`]; the display loop does it. When the shell does not drive the displays (one display, a window, too little memory) the page
//! lists what is connected and says why nothing can be changed here. Only an administrator changes anything.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;

use crate::kit::{Btn, Ev, Kit, Section, Spec, A_HEAD};
use crate::ports::{Draft, DisplaysPort, DisplaysState, Monitor, Output};
use crate::{AREA, GROUP};

const ROLES: [&str; 5] = ["Main display", "Right of the main one", "Left of the main one", "Above the main one", "Below the main one"];
const FEATURES: [&str; 3] = ["Automatic", "Always on (advanced, may be slow or run out of memory)", "Off"];
/// F-SDK-7498: what the page says when the core did not serve the monitors (not the same as no screen answering).
const MONITORS_NOT_SERVED: &str = "Cannot read the monitors from the core: the core did not serve this. This does not mean none answers. Choose Look at monitors to ask again.";

pub struct DisplaysPanel {
    port: Box<dyn DisplaysPort>,
    kit: Kit,
    st: DisplaysState,
    draft: Draft,
    base: Draft,
    touch_sel: usize,
    mons: Option<Vec<Monitor>>,
    /// F-SDK-7498: the core served the monitors the last time they were looked at (false: it did not, so the empty list is not "none answers").
    mons_served: bool,
}

/// What the state in force says as a draft (what the page starts editing).
fn draft_of(st: &DisplaysState) -> Draft {
    let live: Vec<&Output> = st.outputs.iter().filter(|o| o.connected).collect();
    Draft {
        sizes: live.iter().filter_map(|o| o.current.map(|c| (o.name.clone(), c))).collect(),
        primary: live.iter().find(|o| o.primary).map(|o| o.name.clone()),
        placements: live.iter().map(|o| (o.name.clone(), o.placement)).collect(),
        mirror: st.mirror,
    }
}

fn size_text(s: (u32, u32)) -> String {
    format!("{}x{}", s.0, s.1)
}

impl DisplaysPanel {
    pub fn new(port: Box<dyn DisplaysPort>) -> DisplaysPanel {
        let st = port.state();
        let d = draft_of(&st);
        let mut p = DisplaysPanel { port, kit: Kit::new(), st, draft: d.clone(), base: d, touch_sel: 0, mons: None, mons_served: true };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    fn dirty(&self) -> bool {
        self.draft != self.base
    }

    fn single_fb(&self) -> bool {
        !self.st.kms && self.st.outputs.iter().filter(|o| o.connected).count() == 1
    }

    fn live(&self) -> Vec<Output> {
        self.st.outputs.iter().filter(|o| o.connected).cloned().collect()
    }

    fn sync(&mut self) {
        self.st = self.port.state();
        let now = draft_of(&self.st);
        if now != self.base {
            self.draft = now.clone();
            self.base = now;
        }
        let admin = self.port.is_admin();
        let live = self.live();
        let mut sections = Vec::new();
        for (i, o) in live.iter().enumerate() {
            let mut rows = Vec::new();
            let sizes: Vec<String> = o.modes.iter().map(|m| size_text(*m)).collect();
            if !sizes.is_empty() {
                let cur = self.draft.sizes.iter().find(|s| s.0 == o.name).map(|s| s.1).or(o.current);
                let at = cur.and_then(|c| o.modes.iter().position(|m| *m == c)).unwrap_or(0);
                rows.push(Spec::choices(&format!("size:{}", o.name), &format!("{}: size", o.name), if self.st.kms { "Applied for 15 seconds, then kept or undone." } else { "Kept for the next start, when the shell drives this screen itself." }, sizes, at).when(admin).titled("Size"));
            }
            let main = self.draft.primary.as_deref().map_or(o.primary, |p| p == o.name);
            if self.st.kms {
                let role = if self.draft.primary.as_deref() == Some(o.name.as_str()) { 0 } else { 1 + self.draft.placements.iter().find(|p| p.0 == o.name).map_or(0, |p| p.1.min(3)) };
                rows.push(Spec::choice(&format!("role:{}", o.name), &format!("{}: place", o.name), "Which display is the main one, and where this one sits beside it.", &ROLES, role).when(admin && !self.draft.mirror).titled("Place"));
            }
            if !rows.is_empty() {
                sections.push(Section::new(&format!("Display {}: {}{}", i + 1, o.name, if main { " (main)" } else { "" }), rows));
            }
        }
        if self.st.kms {
            sections.push(Section::new("Several displays", vec![Spec::switch("mirror", "Mirror", "Every display shows the same picture; off extends the desktop over them.", self.draft.mirror).when(admin)]));
        }
        sections.push(Section::new("Screen features", vec![Spec::choice("features", "Use layouts and extra displays", "Decided by memory unless you choose.", &FEATURES, self.st.features).when(admin)]));
        self.kit.set(sections);
        self.kit.set_buttons(self.buttons(admin));
        self.kit.lead = self.lead();
        self.kit.tail = self.tail();
    }

    fn buttons(&self, admin: bool) -> Vec<Btn> {
        let mut b = Vec::new();
        if let Some(_secs) = self.st.trial_secs {
            b.push(Btn::new("keep", "Keep", true).when(admin));
            b.push(Btn::new("revert", "Go back", false).when(admin));
        }
        if self.single_fb() {
            b.push(Btn::new("keepsize", "Keep this size for the next start", true).when(admin && self.dirty()));
        } else {
            b.push(Btn::new("apply", "Apply", true).when(admin && self.st.kms && self.dirty()));
        }
        b.push(Btn::new("identify", "Identify", false).when(admin));
        b.push(Btn::new("again", "Look again", false));
        b.push(Btn::new("mon_look", "Look at monitors", false).when(admin));
        if self.mons.as_ref().is_some_and(|m| !m.is_empty()) {
            b.push(Btn::new("mon_choose", "Choose monitor", false).when(admin));
            b.push(Btn::new("mon_up", "Brighter", false).when(admin));
            b.push(Btn::new("mon_down", "Darker", false).when(admin));
        }
        if !self.st.touch.is_empty() {
            b.push(Btn::new("touch_next", "Next touch screen", false));
            b.push(Btn::new("touch_display", "Touch screen: change display", false).when(admin));
            b.push(Btn::new("touch_cal", if self.st.calibrating.is_some() { "Stop calibration" } else { "Touch calibration" }, false).when(admin));
        }
        b
    }

    fn lead(&self) -> Vec<(String, Tone)> {
        let st = &self.st;
        let mut v = Vec::new();
        if st.kms {
            v.push(("The shell drives each display itself (extended or mirrored).".to_string(), Tone::Ok));
        } else {
            let why = if st.why_not.is_empty() { "not decided yet".to_string() } else { st.why_not.clone() };
            v.push((format!("One picture on every screen (the framebuffer): {why}."), Tone::Warn));
        }
        if let Some(secs) = st.trial_secs {
            v.push((format!("Keep these settings? They are undone in {secs} s."), Tone::Warn));
        }
        if self.single_fb() {
            v.push(("This screen is drawn at the size the firmware chose. Choose another size and keep it for the next start, when the shell drives this screen itself (Screen features turns to Always on).".into(), Tone::Neutral));
            if let Some(m) = st.saved_size {
                v.push((format!("Kept for the next start: {}", size_text(m)), Tone::Neutral));
            }
        }
        if !st.memory_line.is_empty() {
            v.push((st.memory_line.clone(), Tone::Neutral));
        }
        if self.live().is_empty() {
            v.push(("No connected display was found.".into(), Tone::Neutral));
        }
        if !self.port.is_admin() {
            v.push(("Only an administrator changes the displays.".into(), Tone::Neutral));
        }
        v
    }

    fn tail(&self) -> Vec<(String, Tone)> {
        let st = &self.st;
        let mut v = Vec::new();
        for (i, t) in st.touch.iter().enumerate() {
            let to = match (&t.display, t.chosen) {
                (Some(d), true) => format!("{d} (chosen)"),
                (Some(d), false) => format!("{d} (matched automatically)"),
                (None, _) => "no display".to_string(),
            };
            v.push((format!("{}Touch screen: {} {} -> {}", if i == self.touch_sel.min(st.touch.len() - 1) { "> " } else { "" }, t.id, t.name, to), Tone::Neutral));
        }
        if let Some(d) = &st.calibrating {
            v.push((format!("Touch calibration: touch the highlighted screen ({d})."), Tone::Warn));
        }
        for n in &st.notes {
            v.push((n.clone(), Tone::Warn));
        }
        if let Some(ms) = &self.mons {
            if !self.mons_served {
                v.push((format!("External monitors (DDC/CI): {MONITORS_NOT_SERVED}"), Tone::Err));
            } else if ms.is_empty() {
                v.push(("External monitors (DDC/CI): none answers.".into(), Tone::Neutral));
            }
            for m in ms {
                let b = match &m.percent {
                    Ok(p) => format!("{p}%"),
                    Err(e) => format!("cannot be read ({e})"),
                };
                v.push((format!("Monitor {}: {b}{}", m.label, if m.chosen { " (chosen)" } else { "" }), Tone::Neutral));
            }
        }
        if self.dirty() {
            v.push(("Changed here, not applied yet: Apply tries it for 15 seconds.".into(), Tone::Warn));
        }
        v
    }

    fn change(&mut self, key: &str, v: i64) {
        if !self.port.is_admin() {
            self.kit.say("Only an administrator changes the displays.", false);
            return;
        }
        let v = v.max(0) as usize;
        if let Some(name) = key.strip_prefix("size:") {
            let Some(size) = self.live().into_iter().find(|o| o.name == name).and_then(|o| o.modes.get(v).copied()) else { return };
            match self.draft.sizes.iter_mut().find(|s| s.0 == name) {
                Some(s) => s.1 = size,
                None => self.draft.sizes.push((name.to_string(), size)),
            }
            self.kit.say(if self.st.kms { format!("{name}: {} (not applied yet).", size_text(size)) } else { format!("{name}: {} (keep it for the next start).", size_text(size)) }, true);
        } else if let Some(name) = key.strip_prefix("role:") {
            if v == 0 {
                self.draft.primary = Some(name.to_string());
                self.kit.say(format!("{name} will be the main display (not applied yet)."), true);
            } else {
                if self.draft.primary.as_deref() == Some(name) {
                    self.draft.primary = self.live().into_iter().find(|o| o.name != name).map(|o| o.name);
                }
                match self.draft.placements.iter_mut().find(|p| p.0 == name) {
                    Some(p) => p.1 = v - 1,
                    None => self.draft.placements.push((name.to_string(), v - 1)),
                }
                self.kit.say(format!("{name} will be {} (not applied yet).", ROLES[v.min(4)].to_lowercase()), true);
            }
        } else if key == "mirror" {
            self.draft.mirror = v == 1;
            self.kit.say(if self.draft.mirror { "Mirror: every display shows the same picture (not applied yet)." } else { "Extend: every display has its own picture (not applied yet)." }, true);
        } else if key == "features" {
            let r = self.port.set_features(v);
            if r.is_ok() {
                self.port.audit("settings.display.features", FEATURES[v.min(2)].split(' ').next().unwrap_or(""));
            }
            self.kit.result(r);
        }
    }

    fn button(&mut self, id: &str) {
        let admin = self.port.is_admin();
        if id != "again" && id != "touch_next" && !admin {
            return self.kit.say("Only an administrator changes the displays.", false);
        }
        match id {
            "keep" => {
                let m = self.port.keep();
                self.kit.say(m, true);
            }
            "revert" => {
                let m = self.port.revert();
                self.kit.say(m, true);
            }
            "apply" => {
                if !self.dirty() {
                    return self.kit.say("Nothing has changed.", true);
                }
                let r = self.port.apply(&self.draft);
                if r.is_ok() {
                    self.port.audit("settings.display.apply", "trial");
                }
                self.kit.result(r);
            }
            "keepsize" => {
                let Some(o) = self.live().into_iter().next() else { return };
                let Some(size) = self.draft.sizes.iter().find(|s| s.0 == o.name).map(|s| s.1) else { return self.kit.say("Nothing has changed: choose a size first.", true) };
                if self.st.features == 2 {
                    return self.kit.say("Screen features are switched off: change that, then keep the size again.", false);
                }
                let r = self.port.save_single_size(&o.name, size);
                if r.is_ok() {
                    self.port.audit("settings.display.resolution", &format!("{} {}", o.name, size_text(size)));
                }
                self.kit.result(r);
            }
            "identify" => {
                let m = self.port.identify();
                self.kit.say(m, true);
            }
            "again" => {
                let m = self.port.look_again();
                self.kit.say(m, true);
            }
            "mon_look" => {
                // F-SDK-7498: a core that did not serve the monitors is not an empty list
                self.mons_served = self.port.monitors_served();
                if !self.mons_served {
                    self.mons = Some(Vec::new());
                    return self.kit.say(MONITORS_NOT_SERVED, false);
                }
                let m = self.port.monitors();
                self.kit.say(if m.is_empty() { "No external monitor answers over DDC/CI (the kernel may lack the I2C driver, or the screen is built in).".to_string() } else { format!("{} monitor(s) looked at; Choose monitor picks the one to set.", m.len()) }, !m.is_empty());
                self.mons = Some(m);
            }
            "mon_choose" => {
                let ids: Vec<String> = self.mons.as_ref().map(|m| m.iter().map(|x| x.id.clone()).collect()).unwrap_or_default();
                if ids.is_empty() {
                    return self.kit.say("Look at the monitors first: none that answers over DDC/CI is known yet.", false);
                }
                let at = self.mons.as_ref().and_then(|m| m.iter().position(|x| x.chosen));
                let next = match at {
                    None => Some(ids[0].clone()),
                    Some(i) => ids.get(i + 1).cloned(),
                };
                match self.port.monitor_choose(next.as_deref()) {
                    Ok(()) => {
                        self.port.audit("settings.display.monitor_choose", next.as_deref().unwrap_or("none"));
                        self.mons = Some(self.port.monitors());
                        self.kit.say(match next {
                            Some(i) => format!("Monitor {i} is chosen: Brighter and Darker change only its brightness."),
                            None => "No monitor is chosen now.".to_string(),
                        }, true);
                    }
                    Err(e) => self.kit.say(e, false),
                }
            }
            "mon_up" | "mon_down" => {
                let Some(cur) = self.mons.as_ref().and_then(|m| m.iter().find(|x| x.chosen)).and_then(|m| m.percent.clone().ok()) else {
                    return self.kit.say("Choose a monitor first (Look at monitors, then Choose monitor).", false);
                };
                let want = if id == "mon_up" { cur.saturating_add(10).min(100) } else { cur.saturating_sub(10).max(1) };
                match self.port.monitor_brightness(want) {
                    Ok(got) => {
                        self.port.audit("settings.display.monitor_brightness", &format!("{got}%"));
                        self.mons = Some(self.port.monitors());
                        self.kit.say(format!("The monitor now reads back {got}%."), true);
                    }
                    Err(e) => self.kit.say(e, false),
                }
            }
            "touch_next" => {
                let n = self.st.touch.len();
                self.touch_sel = if n == 0 { 0 } else { (self.touch_sel + 1) % n };
                self.kit.say("Next touch screen selected.", true);
            }
            "touch_display" => {
                let names: Vec<String> = self.live().into_iter().map(|o| o.name).collect();
                let Some(t) = self.st.touch.get(self.touch_sel.min(self.st.touch.len().saturating_sub(1))).cloned() else { return self.kit.say("No touch screen was found.", false) };
                let kept = t.display.clone().filter(|_| t.chosen);
                let next = match kept.as_ref().and_then(|s| names.iter().position(|n| n == s)) {
                    None => names.first().cloned(),
                    Some(i) => names.get(i + 1).cloned(),
                };
                let r = self.port.touch_set(&t.id, next.as_deref());
                if r.is_ok() {
                    self.port.audit("settings.display.touch", &format!("{} {}", t.id, next.as_deref().unwrap_or("automatic")));
                }
                self.kit.result(r);
            }
            "touch_cal" => {
                let m = self.port.touch_calibrate(self.st.calibrating.is_none());
                self.kit.say(m, true);
            }
            _ => {}
        }
    }

    /// The chat tools of the page (the names the assistant has today).
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("displays_status", "Say which displays are connected, their size, which is the main one and whether the shell drives them.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("displays_look_again", "Ask the kernel to read the connected displays again.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("displays_size_set", "Set the size of one display (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"output\":{\"type\":\"string\"},\"width\":{\"type\":\"integer\"},\"height\":{\"type\":\"integer\"}},\"required\":[\"output\",\"width\",\"height\"]}", true),
            ToolSpec::new("monitor_brightness", "List the external monitors that answer over DDC/CI with their brightness.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("monitor_choose", "Choose the external monitor whose brightness is set (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}}}", true),
            ToolSpec::new("monitor_brightness_set", "Set the brightness of the chosen external monitor (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"percent\":{\"type\":\"integer\"}},\"required\":[\"percent\"]}", true),
        ]
    }
}

impl SettingsPanel for DisplaysPanel {
    fn id(&self) -> &'static str {
        "displays"
    }
    fn title(&self) -> String {
        "Displays".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "displays monitors external second screen extend mirror arrangement resolution primary main identify layout panes memory screen features hdmi displayport edp"
    }
    fn gate(&self) -> Gate {
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "DisplaysPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.live().len();
        Some(format!("{n} display{} connected", if n == 1 { "" } else { "s" }))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        DisplaysPanel::specs()
    }

    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: the six tools of the page over the same port calls, administrator check and audit lines as its buttons (a refused change says why in
    /// words). To remove: delete this with `runs_tools`; the page's buttons do not depend on it.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let a = iyakki_ui_sdk::toolargs::Args::parse(args_json)?;
        let only_admin = |p: &DisplaysPanel| if p.port.is_admin() { Ok(()) } else { Err("Only an administrator changes the displays.".to_string()) };
        match tool {
            "displays_status" => Ok(self.lead().into_iter().chain(self.tail()).map(|(t, _)| t).collect::<Vec<_>>().join(" ")),
            "displays_look_again" => Ok(self.port.look_again()),
            "displays_size_set" => {
                only_admin(self)?;
                let output = a.str("output").ok_or("Say the display name, for example DP-1.")?.to_string();
                let w = a.uint("width").ok_or("Say the width in pixels.")? as u32;
                let h = a.uint("height").ok_or("Say the height in pixels.")? as u32;
                if self.st.features == 2 {
                    return Err("Screen features are switched off: change that, then set the size again.".into());
                }
                let r = self.port.save_single_size(&output, (w, h))?;
                self.port.audit("settings.display.resolution", &format!("{output} {}", size_text((w, h))));
                Ok(r)
            }
            "monitor_brightness" => {
                only_admin(self)?;
                if !self.port.monitors_served() {
                    return Ok(MONITORS_NOT_SERVED.to_string());
                }
                let ms = self.port.monitors();
                if ms.is_empty() {
                    return Ok("No external monitor answers over DDC/CI (the kernel may lack the I2C driver, or the screen is built in).".into());
                }
                let lines: Vec<String> = ms
                    .iter()
                    .map(|m| {
                        let level = match &m.percent {
                            Ok(p) => format!("{p}%"),
                            Err(e) => format!("cannot read ({e})"),
                        };
                        format!("{} ({}): {level}{}", m.label, m.id, if m.chosen { ", chosen" } else { "" })
                    })
                    .collect();
                Ok(lines.join("; "))
            }
            "monitor_choose" => {
                only_admin(self)?;
                let id = a.str("id").map(str::to_string);
                if let Some(want) = &id {
                    if !self.port.monitors().iter().any(|m| &m.id == want) {
                        return Err(format!("No monitor {want} answers over DDC/CI. Ask for monitor_brightness to list them."));
                    }
                }
                self.port.monitor_choose(id.as_deref())?;
                self.port.audit("settings.display.monitor_choose", id.as_deref().unwrap_or("none"));
                Ok(match id {
                    Some(i) => format!("Monitor {i} is chosen: monitor_brightness_set changes only its brightness."),
                    None => "No monitor is chosen now.".to_string(),
                })
            }
            "monitor_brightness_set" => {
                only_admin(self)?;
                let want = a.uint("percent").ok_or("Say the brightness as a percent, 1 to 100.")?;
                if !(1..=100).contains(&want) {
                    return Err("The brightness is a percent from 1 to 100.".into());
                }
                if !self.port.monitors().iter().any(|m| m.chosen) {
                    return Err("Choose a monitor first (monitor_choose).".into());
                }
                let got = self.port.monitor_brightness(want as u32)?;
                self.port.audit("settings.display.monitor_brightness", &format!("{got}%"));
                Ok(format!("The monitor now reads back {got}%."))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        // a tile of the arrangement picture: that display becomes the main one in the draft
        if let UiEvent::Action(a) = ev {
            if let Some(i) = a.checked_sub(A_HEAD).map(|n| n as usize).filter(|n| *n < 32) {
                if let Some(o) = self.live().get(i).cloned() {
                    if self.st.kms {
                        self.change(&format!("role:{}", o.name), 0);
                        self.sync();
                    }
                }
                return Flow::Stay;
            }
        }
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v),
            Ev::Button(b) => self.button(&b),
            Ev::None => {}
        }
        // the state of the display loop moves on its own (the trial counts down): read it at every beat
        if matches!(ev, UiEvent::Resized | UiEvent::Action(_) | UiEvent::Key(_) | UiEvent::Tick) {
            if !matches!(ev, UiEvent::Tick) || self.port.state() != self.st {
                self.sync();
            }
        }
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |c, cx, area| arrangement(c, cx, area, &self.st, &self.draft));
    }
}

/// A small picture of the arrangement (two or more displays), above the rows: every display a box with its number, the main one with the accent.
fn arrangement(c: &mut dyn Canvas, cx: &UiCx, area: Rect, st: &DisplaysState, draft: &Draft) -> f32 {
    let live: Vec<&Output> = st.outputs.iter().filter(|o| o.connected).collect();
    if live.len() < 2 {
        return 0.0;
    }
    let th = cx.colors();
    let m = cx.metrics();
    let (mut x1, mut y1) = (1i32, 1i32);
    for o in &live {
        let (w, h) = o.current.unwrap_or((1920, 1080));
        x1 = x1.max(o.pos.0 + w as i32);
        y1 = y1.max(o.pos.1 + h as i32);
    }
    let box_h = m.em(8.0).min(area.h * 0.4).max(m.min_target());
    let sc = (box_h / y1 as f32).min((area.w * 0.5) / x1 as f32);
    for (i, o) in live.iter().enumerate() {
        let (w, h) = o.current.unwrap_or((1920, 1080));
        let r = Rect::new(area.x + o.pos.0 as f32 * sc, area.y + o.pos.1 as f32 * sc, (w as f32 * sc - 2.0).max(m.min_target()), (h as f32 * sc - 2.0).max(m.min_target()));
        let main = draft.primary.as_deref().map_or(o.primary, |p| p == o.name);
        c.rrect(r, m.radius(iyakki_ui_sdk::tokens::Radius::Sm), if main { th.card_sel } else { th.card });
        c.outline(r, m.radius(iyakki_ui_sdk::tokens::Radius::Sm), 1.0, th.accent);
        let size = m.size(iyakki_ui_sdk::size::TypeRole::Label);
        let n = (i + 1).to_string();
        let tw = c.measure(size, &n, iyakki_ui_sdk::canvas::TextStyle::Bold);
        c.text(r.x + (r.w - tw) / 2.0, r.y + (r.h - size) / 2.0, size, th.text, &n, iyakki_ui_sdk::canvas::TextStyle::Bold);
        c.hit(r, iyakki_ui_sdk::canvas::Hit::new(if st.kms { A_HEAD + i as u32 } else { 0 }, format!("display {} {}", i + 1, o.name), if st.kms { iyakki_ui_sdk::canvas::Role::Button } else { iyakki_ui_sdk::canvas::Role::Text }).with_state(if main { iyakki_ui_sdk::canvas::Hit::SELECTED } else { 0 }));
    }
    box_h + m.gap(iyakki_ui_sdk::tokens::Space::Md)
}
