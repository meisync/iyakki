//! Settings, System sounds: the short cues for signing in, signing out, a new notification and a finished job. A master switch (on by default), the
//! level of the cues below IYAKKI's volume (12 dB by default, so they never startle), a switch for each cue and a Preview button for each. The cues go
//! through the output and the volume of the Sound page, are silent when sound is muted or there is no output, and the page is hidden in cloud mode
//! with the Sound page. An administrator changes them; everyone may preview.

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
use crate::ports::{SystemSounds, SystemSoundsPort, MAX_OFFSET_DB, MIN_OFFSET_DB};
use crate::{AREA, GROUP};

pub struct SystemSoundsPanel {
    port: Box<dyn SystemSoundsPort>,
    kit: Kit,
    sounds: SystemSounds,
}

impl SystemSoundsPanel {
    pub fn new(port: Box<dyn SystemSoundsPort>) -> SystemSoundsPanel {
        let sounds = port.get();
        let mut p = SystemSoundsPanel { port, kit: Kit::new(), sounds };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn sync(&mut self) {
        let s = self.port.get();
        let admin = self.port.is_admin();
        let mut rows = vec![
            Spec::switch("enabled", "System sounds", "Short quiet sounds for signing in and out, notifications and finished jobs.", s.enabled).when(admin),
            Spec::slider("level", "Level", "How much quieter than IYAKKI's volume the cues are.", MIN_OFFSET_DB, MAX_OFFSET_DB, 1, "dB", i64::from(s.offset_db)).when(admin),
        ];
        rows.extend(s.cues.iter().map(|c| Spec::switch(&format!("cue:{}", c.id), &c.label, &c.feel, c.on).when(admin)));
        self.kit.set(vec![Section::new("", rows)]);
        self.kit.set_buttons(s.cues.iter().map(|c| Btn::new(&format!("preview:{}", c.id), &format!("Preview {}", c.label), false)).collect());
        self.kit.lead = if self.port.muted() { vec![("Sound is muted in Settings, Sound, so the cues are silent too.".into(), Tone::Err)] } else { Vec::new() };
        self.kit.tail = vec![(format!("The cues go through the output and volume of Settings, Sound, {} dB below it. No sound when there is no output.", s.offset_db.abs()), Tone::Neutral)];
        self.sounds = s;
    }

    fn change(&mut self, key: &str, v: i64) {
        if !self.port.is_admin() {
            self.kit.say("Only administrators change the system sounds.", false);
            return;
        }
        let (what, r) = if key == "enabled" {
            (("settings.sysnd", format!("all {}", if v != 0 { "on" } else { "off" })), self.port.set_enabled(v != 0))
        } else if key == "level" {
            (("settings.sysnd.level", v.to_string()), self.port.set_offset(v as i32))
        } else if let Some(id) = key.strip_prefix("cue:") {
            (("settings.sysnd", format!("{id} {}", if v != 0 { "on" } else { "off" })), self.port.set_cue(id, v != 0))
        } else {
            return;
        };
        if r.is_ok() {
            self.port.audit(what.0, &what.1);
        }
        self.kit.result(r);
    }

    /// F-SDK-2900: the state in words, as the rows show it.
    fn status_words(&self) -> String {
        let s = self.port.get();
        let cues: Vec<String> = s.cues.iter().map(|c| format!("{}: {}", c.label, if c.on { "on" } else { "off" })).collect();
        format!("System sounds are {}. Level: {} dB from IYAKKI's volume. {}.{}", if s.enabled { "on" } else { "off" }, s.offset_db, cues.join(", "), if self.port.muted() { " Sound is muted in Settings, Sound, so the cues are silent." } else { "" })
    }

    /// F-SDK-2900: switch the master or one cue (named by its id or its label), or set the level, through the page's own `change` (same right, same audit line).
    /// The level must lie in the page's range (it is refused, not clamped); a state that is already so changes and audits nothing.
    fn set_by_tool(&mut self, a: &Args) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only administrators change the system sounds.".into());
        }
        let s = self.port.get();
        let (cue, enabled, level) = (a.str("cue"), a.bool("enabled"), a.num("offset_db"));
        if cue.is_none() && enabled.is_none() && level.is_none() {
            return Err("Say what to change: enabled (all sounds), cue with enabled, and/or offset_db (-30 to 0).".into());
        }
        let mut plan: Vec<(String, i64)> = Vec::new();
        if let Some(name) = cue {
            let on = enabled.ok_or("A cue needs enabled: true or false.")?;
            let Some(c) = s.cues.iter().find(|c| c.id.eq_ignore_ascii_case(name.trim()) || c.label.eq_ignore_ascii_case(name.trim())) else {
                return Err(format!("There is no cue called {name}. The cues are {}.", s.cues.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join(", ")));
            };
            if c.on != on {
                plan.push((format!("cue:{}", c.id), i64::from(on)));
            }
        } else if let Some(on) = enabled {
            if s.enabled != on {
                plan.push(("enabled".into(), i64::from(on)));
            }
        }
        if let Some(db) = level {
            if db.fract() != 0.0 || db < MIN_OFFSET_DB as f64 || db > MAX_OFFSET_DB as f64 {
                return Err(format!("The level goes from {MIN_OFFSET_DB} to {MAX_OFFSET_DB} dB."));
            }
            if db as i32 != s.offset_db {
                plan.push(("level".into(), db as i64));
            }
        }
        if plan.is_empty() {
            return Ok("Nothing to change: it is as asked.".into());
        }
        for (key, v) in plan {
            self.kit.clear_status();
            self.change(&key, v);
            match self.kit.status() {
                Some((t, true)) => {
                    let _ = t;
                }
                Some((t, false)) => return Err(t.to_string()),
                None => return Err("Nothing was changed.".into()),
            }
        }
        self.sync();
        Ok(self.status_words())
    }

    /// The chat tools of the page.
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("system_sounds_status", "Say whether system sounds are on, their level and which cues are on.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("system_sounds_set", "Switch system sounds or one cue on or off, or set their level (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"enabled\":{\"type\":\"boolean\"},\"cue\":{\"type\":\"string\"},\"offset_db\":{\"type\":\"integer\"}}}", true),
        ]
    }
}

impl SettingsPanel for SystemSoundsPanel {
    fn id(&self) -> &'static str {
        "systemsounds"
    }
    fn title(&self) -> String {
        "System sounds".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "system sounds chime login logout sign out notification alert job done sound effects cue beep volume quiet preview"
    }
    fn gate(&self) -> Gate {
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "SystemSoundsPort"
    }
    fn summary(&self) -> Option<String> {
        Some(if self.sounds.enabled { format!("on, {} dB", self.sounds.offset_db) } else { "off".to_string() })
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        SystemSoundsPanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "system_sounds_status" => Ok(self.status_words()),
            "system_sounds_set" => self.set_by_tool(&Args::parse(args_json)?),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v),
            Ev::Button(b) => {
                if let Some(id) = b.strip_prefix("preview:") {
                    let r = self.port.preview(id);
                    if r.is_ok() {
                        self.port.audit("settings.sysnd.preview", id);
                    }
                    self.kit.result(r);
                }
            }
            Ev::None => {}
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
