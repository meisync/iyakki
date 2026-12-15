//! Settings, Screen saver and screen off: what the screen does when nobody has touched the machine for a while, the automatic lock and Lock now.
//! One row per choice. Everyone changes their own choices; a guest uses the standard ones and can only preview; an administrator also sets what the
//! sign-in screen does. The shell reads the choices again every second, so a change acts at once.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::toolargs::Args;

use crate::kit::{Btn, Ev, Kit, Section, Spec};
use crate::ports::{Saver, ScreensaverPort, AFTER, AUTO_LOCK, DIM, FIRST, STYLES, THEN};
use crate::{AREA, GROUP};

pub struct ScreensaverPanel {
    port: Box<dyn ScreensaverPort>,
    kit: Kit,
}

fn minutes(m: u32, zero: &str) -> String {
    if m == 0 { zero.to_string() } else { format!("{m} min") }
}

fn after_labels() -> Vec<String> {
    AFTER.iter().map(|m| minutes(*m, "Never")).collect()
}

fn then_labels() -> Vec<String> {
    THEN.iter().map(|m| minutes(*m, "Not at all")).collect()
}

fn dim_labels() -> Vec<String> {
    DIM.iter().map(|p| if *p == 0 { "Do not dim".to_string() } else { format!("{p}%") }).collect()
}

fn lock_labels() -> Vec<String> {
    AUTO_LOCK.iter().map(|m| minutes(*m, "Never")).collect()
}

impl ScreensaverPanel {
    pub fn new(port: Box<dyn ScreensaverPort>) -> ScreensaverPanel {
        let mut p = ScreensaverPanel { port, kit: Kit::new() };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn sync(&mut self) {
        let (admin, guest) = (self.port.is_admin(), self.port.is_guest());
        let c = self.port.person();
        let saver_on = c.first == 1;
        let own = !guest;
        let mut sections = vec![Section::new("", vec![
            Spec::choice("first", "When the screen is idle", "What happens when nobody has touched the keyboard, mouse or screen for a while. Sound and running jobs are not stopped.", &FIRST, c.first).when(own),
            Spec::choices("after", "Idle for", "How long without a key, a click or a touch. Music, video, a waiting approval and a warning on screen keep the screen on.", after_labels(), c.after).when(own),
            Spec::choices("then", "Then turn the screen off after", "More minutes after the screen saver started. Only used with the screen saver.", then_labels(), c.then).when(own && saver_on),
            Spec::choice("style", "Screen saver style", "Always on black, always moving slowly. The small logo is the gentlest on OLED screens.", &STYLES, c.style).when(own),
            Spec::choices("dim", "Dim the screen first", "Laptops: lower the backlight to this level when the screen saver starts, or just before the screen goes off.", dim_labels(), c.dim).when(own),
            Spec::choice("battery", "Shorter on battery", "While running on the battery everything above happens after half the time.", &["On: half the time", "Off"], if c.battery_shorter { 0 } else { 1 }).when(own),
            Spec::choices("autolock", "Lock the screen when idle", "Asks for your password after this long without a key, a click or a touch. You stay signed in, your apps and runs go on, your vault closes until you unlock. Never by default.", lock_labels(), self.port.auto_lock()).when(own),
        ])];
        if admin {
            let s = self.port.signin();
            sections.push(Section::new("Sign-in screen (administrators)", vec![
                Spec::choice("si_first", "Sign-in screen: when idle", "Before anyone has signed in. Starts as a screen saver after 5 minutes, off 10 minutes later.", &FIRST, s.first),
                Spec::choices("si_after", "Sign-in screen: idle for", "How long the sign-in screen waits.", after_labels(), s.after),
                Spec::choices("si_then", "Sign-in screen: then turn off after", "More minutes after its screen saver started.", then_labels(), s.then).when(s.first == 1),
            ]));
        }
        self.kit.set(sections);
        self.kit.set_buttons(vec![Btn::new("preview", "Preview now", true), Btn::new("lock", "Lock now", false).when(own)]);
        self.kit.lead = if guest { vec![("Guests use the standard choices (screen saver after 10 minutes). You can still preview.".into(), Tone::Neutral)] } else { Vec::new() };
        self.kit.tail = vec![("Preview shows the screen saver for 5 seconds, or until you press a key or move the mouse. Lock now is the same as Super+L or Lock on the Power menu; the screen also locks when the computer goes to sleep.".into(), Tone::Neutral)];
    }

    fn change(&mut self, key: &str, v: i64) {
        let v = v.max(0) as usize;
        let signin = key.starts_with("si_");
        if self.port.is_guest() {
            self.kit.say("Guests use the standard choices.", true);
            return;
        }
        if signin && !self.port.is_admin() {
            self.kit.say("Only administrators change the sign-in screen.", true);
            return;
        }
        if key == "autolock" {
            let r = self.port.set_auto_lock(v);
            match r {
                Ok(()) => {
                    let m = AUTO_LOCK.get(v).copied().unwrap_or(0);
                    self.port.audit("settings.lockscreen", &format!("automatic lock: {}", minutes(m, "never")));
                    self.kit.say("Saved.", true);
                }
                Err(e) => self.kit.say(e, false),
            }
            return;
        }
        let mut c: Saver = if signin { self.port.signin() } else { self.port.person() };
        let what = match key.trim_start_matches("si_") {
            "first" if v < FIRST.len() => {
                c.first = v;
                format!("when idle: {}", FIRST[v])
            }
            "after" if v < AFTER.len() => {
                c.after = v;
                format!("idle for: {}", minutes(AFTER[v], "never"))
            }
            "then" if v < THEN.len() => {
                if c.first != 1 {
                    return self.kit.say("This only applies with the screen saver.", true);
                }
                c.then = v;
                format!("then off after: {}", minutes(THEN[v], "not at all"))
            }
            "style" if v < STYLES.len() => {
                c.style = v;
                format!("style: {}", STYLES[v])
            }
            "dim" if v < DIM.len() => {
                c.dim = v;
                format!("dim: {}%", DIM[v])
            }
            "battery" if v < 2 => {
                c.battery_shorter = v == 0;
                format!("shorter on battery: {}", if v == 0 { "on" } else { "off" })
            }
            _ => return,
        };
        let r = if signin { self.port.save_signin(&c) } else { self.port.save_person(&c) };
        match r {
            Ok(()) => {
                self.port.audit(if signin { "settings.screensaver.signin" } else { "settings.screensaver" }, &what);
                self.kit.say("Saved.", true);
            }
            Err(e) => self.kit.say(e, false),
        }
    }

    fn outcome(&self) -> Result<String, String> {
        match self.kit.status() {
            Some((t, true)) => Ok(t.to_string()),
            Some((t, false)) => Err(t.to_string()),
            None => Err("Nothing was changed.".into()),
        }
    }

    fn lock_words(&self) -> String {
        match AUTO_LOCK.get(self.port.auto_lock()).copied().unwrap_or(0) {
            0 => "The screen never locks by itself (Lock now still works).".to_string(),
            m => format!("The screen locks by itself after {m} min of idle time."),
        }
    }

    /// F-SDK-2900: the person's own choices in words, as the rows show them (the sign-in screen's choices are the administrators' page rows, not a tool).
    fn status_words(&self) -> String {
        let c = self.port.person();
        format!(
            "When the screen is idle: {}. Idle for: {}. Then turn the screen off after: {} (only with the screen saver). Screen saver style: {}. Dim the screen first: {}. Shorter on battery: {}. {}",
            FIRST[c.first.min(FIRST.len() - 1)],
            minutes(AFTER[c.after.min(AFTER.len() - 1)], "never"),
            minutes(THEN[c.then.min(THEN.len() - 1)], "not at all"),
            STYLES[c.style.min(STYLES.len() - 1)],
            dim_labels()[c.dim.min(DIM.len() - 1)],
            if c.battery_shorter { "on (half the time)" } else { "off" },
            self.lock_words()
        )
    }

    /// F-SDK-2900: set the person's choices by their values (first, after_min, then_off_min, style, dim_pct, battery_shorter), through the same `change`
    /// as the rows: same saving, same audit line. Every value must be one the page offers; all are checked before the first is saved.
    fn set_by_tool(&mut self, a: &Args) -> Result<String, String> {
        if self.port.is_guest() {
            return Err("Guests use the standard choices.".into());
        }
        let c = self.port.person();
        let find_name = |list: &[&str], v: &str| list.iter().position(|n| n.eq_ignore_ascii_case(v.trim()));
        let find_num = |list: &[u32], v: u64, what: &str, zero: &str| list.iter().position(|m| u64::from(*m) == v).ok_or_else(|| format!("{what} goes by these values: {}.", list.iter().map(|m| if *m == 0 { zero.to_string() } else { m.to_string() }).collect::<Vec<_>>().join(", ")));
        let mut plan: Vec<(&str, usize)> = Vec::new();
        if let Some(v) = a.str("first") {
            plan.push(("first", find_name(&FIRST, v).ok_or_else(|| format!("When idle goes by: {}.", FIRST.join(", ")))?));
        }
        if let Some(v) = a.uint("after_min") {
            plan.push(("after", find_num(&AFTER, v, "Idle for (after_min)", "0 = never")?));
        }
        if let Some(v) = a.uint("then_off_min") {
            plan.push(("then", find_num(&THEN, v, "Then turn off (then_off_min)", "0 = not at all")?));
        }
        if let Some(v) = a.str("style") {
            plan.push(("style", find_name(&STYLES, v).ok_or_else(|| format!("The styles are {}.", STYLES.join(", ")))?));
        }
        if let Some(v) = a.uint("dim_pct") {
            plan.push(("dim", find_num(&DIM, v, "Dim (dim_pct)", "0 = do not dim")?));
        }
        if let Some(b) = a.bool("battery_shorter") {
            plan.push(("battery", if b { 0 } else { 1 }));
        }
        if plan.is_empty() {
            return Err("Say what to change: first, after_min, then_off_min, style, dim_pct and/or battery_shorter.".into());
        }
        let first_after = plan.iter().find(|(k, _)| *k == "first").map_or(c.first, |(_, v)| *v);
        if plan.iter().any(|(k, _)| *k == "then") && first_after != 1 {
            return Err("The second delay only applies with the screen saver.".into());
        }
        let mut said = Vec::new();
        for (key, v) in plan {
            let same = match key {
                "first" => c.first == v,
                "after" => c.after == v,
                "then" => c.then == v,
                "style" => c.style == v,
                "dim" => c.dim == v,
                _ => c.battery_shorter == (v == 0),
            };
            if same {
                continue;
            }
            self.kit.clear_status();
            self.change(key, v as i64);
            said.push(self.outcome()?);
        }
        self.sync();
        Ok(if said.is_empty() { "Nothing to change: it is as asked.".into() } else { "Saved.".into() })
    }

    /// The chat tools of the page.
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("screensaver_status", "Say what the screen does when idle, the screen saver style and the automatic lock.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("screensaver_set", "Change the screen saver choices of the person who is signed in; the person is asked.", "{\"type\":\"object\",\"properties\":{\"first\":{\"type\":\"string\"},\"after_min\":{\"type\":\"integer\"},\"then_off_min\":{\"type\":\"integer\"},\"style\":{\"type\":\"string\"},\"dim_pct\":{\"type\":\"integer\"},\"battery_shorter\":{\"type\":\"boolean\"}}}", true),
            ToolSpec::new("screensaver_preview", "Show the screen saver for five seconds; the person is asked.", "{\"type\":\"object\",\"properties\":{}}", true),
            ToolSpec::new("lock_screen_status", "Say when the screen locks by itself.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("lock_screen_set_auto", "Set the minutes of idle time before the screen locks; the person is asked.", "{\"type\":\"object\",\"properties\":{\"minutes\":{\"type\":\"integer\"}},\"required\":[\"minutes\"]}", true),
            ToolSpec::new("lock_screen", "Lock the screen now.", "{\"type\":\"object\",\"properties\":{}}", false),
        ]
    }
}

impl SettingsPanel for ScreensaverPanel {
    fn id(&self) -> &'static str {
        "screensaver"
    }
    fn title(&self) -> String {
        "Screen saver".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "screen saver screensaver screen off blank sleep idle timeout dim backlight logo animation oled burn-in lock power saving battery wake black display turn off monitor"
    }
    fn gate(&self) -> Gate {
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "ScreensaverPort"
    }
    fn summary(&self) -> Option<String> {
        let c = self.port.person();
        Some(format!("{} after {}", FIRST[c.first.min(2)].to_lowercase(), minutes(AFTER[c.after.min(AFTER.len() - 1)], "never")))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        ScreensaverPanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the readings and the two settings run here. "Show the screen saver" and "Lock the screen now" do something at once and go through the
    /// core's own tools (a card and one audit line), so this page says so in words.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "screensaver_status" => Ok(self.status_words()),
            "lock_screen_status" => Ok(self.lock_words()),
            "screensaver_set" => self.set_by_tool(&Args::parse(args_json)?),
            "lock_screen_set_auto" => {
                if self.port.is_guest() {
                    return Err("Guests use the standard choices.".into());
                }
                let m = Args::parse(args_json)?.uint("minutes").ok_or("Say minutes: 0 (never), 5, 10, 15, 30 or 60.")?;
                let i = AUTO_LOCK.iter().position(|x| u64::from(*x) == m).ok_or("The screen locks after 0 (never), 5, 10, 15, 30 or 60 minutes.")?;
                if i == self.port.auto_lock() {
                    return Ok(self.lock_words());
                }
                self.kit.clear_status();
                self.change("autolock", i as i64);
                self.sync();
                self.outcome().map(|_| self.lock_words())
            }
            "screensaver_preview" | "lock_screen" => Err("This does something at once, so the core's own tool of the same name does it (it asks, and keeps one audit line).".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v),
            Ev::Button(b) if b == "preview" => {
                self.port.preview();
                self.kit.say("Showing the screen saver for 5 seconds. Press a key or move the mouse to stop it.", true);
            }
            Ev::Button(b) if b == "lock" => {
                if self.port.is_guest() {
                    self.kit.say("Guests have no password to lock with.", true);
                } else {
                    self.port.lock_now();
                    self.kit.say("Locking the screen.", true);
                }
            }
            _ => {}
        }
        if matches!(ev, UiEvent::Resized | UiEvent::Action(_) | UiEvent::Key(_)) {
            self.sync();
        }
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |_, _, _| 0.0);
    }
}
