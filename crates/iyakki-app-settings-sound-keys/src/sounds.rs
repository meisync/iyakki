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
