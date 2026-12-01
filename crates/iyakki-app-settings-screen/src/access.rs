//! Settings, Accessibility: the screen reader, high contrast, text size, the large pointer, the big focus ring, reduced motion, sticky keys,
//! slow keys, typing echo and braille. Everything here is the person's own (no administrator needed); the shell applies a change within a second.
//! Every row is a switch or a choice, so the page works from the keyboard and, through the keyboard walk, by a person who hears it.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;

use crate::kit::{Btn, Ev, Kit, Section, Spec};
use crate::ports::{Access, AccessPort, SLOW_KEYS};
use crate::{AREA, GROUP};

pub struct AccessPanel {
    port: Box<dyn AccessPort>,
    kit: Kit,
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

impl AccessPanel {
    pub fn new(port: Box<dyn AccessPort>) -> AccessPanel {
        let mut p = AccessPanel { port, kit: Kit::new() };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn sync(&mut self) {
        let a = self.port.get();
        let voice = self.port.voice_ready();
        let (level, names) = self.port.text_size();
        let slow: Vec<String> = SLOW_KEYS.iter().map(|m| if *m == 0 { "Off".to_string() } else { format!("{m} ms") }).collect();
        let reader_help = if voice { "Speaks what you move to, messages and errors. Super+Alt+S turns it on or off anywhere, also at sign-in." } else { "No reading voice is installed yet: set one up in Settings, Voice. Super+Alt+S turns it on or off anywhere." };
        let rows = vec![
            Spec::switch("reader", "Screen reader", reader_help, a.screen_reader),
            Spec::switch("notices", "Read messages and errors aloud", "Toasts, errors and notices, not only the control you moved to.", a.speak_notices),
            Spec::switch("contrast", "High contrast", "Black and white with a yellow accent and thick borders; every text at least 7 to 1.", a.high_contrast),
            Spec::choices("size", "Text size", "Bigger text and buttons, kept for you (also in Display).", names, level),
            Spec::switch("pointer", "Large mouse pointer", "A bigger pointer on the screen.", a.large_pointer),
            Spec::switch("ring", "Big focus ring", "A thicker ring round the control that has the focus.", a.big_ring),
            Spec::switch("motion", "Reduce motion", "No moving background, no blinking caret.", a.reduce_motion),
            Spec::switch("sticky", "Sticky keys", "Shift, Ctrl, Alt and Super stay on for the next key.", a.sticky_keys),
            Spec::choices("slow", "Slow keys", "A key counts only after it was held a moment.", slow, a.slow_keys),
            Spec::switch("echo", "Typing echo", "Say each letter as it is typed into a text field while the reader is on. A password field is never spoken.", a.typing_echo),
            Spec::switch("braille", "Braille display", "Sends what the reader says to a connected braille display (USB HID braille standard). The reader needs to be on.", a.braille),
            Spec::switch("grade2", "Contracted braille", "Grade 2: word signs and group signs so a line takes fewer cells. Off writes one cell a letter.", a.braille_contracted),
        ];
        self.kit.set(vec![Section::new("", rows)]);
        self.kit.set_buttons(vec![Btn::new("test", "Test the voice", false).when(voice)]);
        self.kit.lead = Vec::new();
        self.kit.tail = vec![
            ("Key repeat speed and delay are in Keyboard. Without a mouse: Super+Alt+Right and Left move through the controls of the screen, Super+Alt+Enter presses the one marked, Super+Alt+R says the last thing again.".into(), Tone::Neutral),
            ("Not covered: web pages in the Browser, tiles that run as WebAssembly, third-party tiles that do not use the toolkit controls, and Braille. See docs/ACCESSIBILITY.md.".into(), Tone::Neutral),
        ];
    }

    /// Save one change of the person's choices, audit it, and say it in the old page's words.
    fn change(&mut self, key: &str, v: i64) {
        if key == "size" {
            let r = self.port.set_text_size(v.max(0) as usize);
            if r.is_ok() {
                self.port.audit("settings.accessibility", "text size");
            }
            self.kit.result(r);
            return;
        }
        let mut a: Access = self.port.get();
        let on = v != 0;
        let (what, said): (String, String) = match key {
            "reader" => {
                a.screen_reader = on;
                ("screen reader".into(), if on && !self.port.voice_ready() { "Screen reader on, but no reading voice is installed, so it cannot speak yet. Set one up in Settings, Voice.".to_string() } else { format!("Screen reader {}. Super+Alt+S turns it on or off from any screen, also at sign-in.", on_off(on)) })
            }
            "notices" => {
                a.speak_notices = on;
                ("speak notices".into(), format!("Messages, errors and notices are {} read aloud.", if on { "now" } else { "no longer" }))
            }
            "contrast" => {
                a.high_contrast = on;
                (format!("high contrast {}", on_off(on)), format!("High contrast {}.", on_off(on)))
            }
            "pointer" => {
                a.large_pointer = on;
                ("large pointer".into(), format!("Large pointer {} (it grows when the pointer moves next).", on_off(on)))
            }
            "ring" => {
                a.big_ring = on;
                ("big focus ring".into(), format!("Big focus ring {}.", on_off(on)))
            }
            "motion" => {
                a.reduce_motion = on;
                ("reduce motion".into(), format!("Reduced motion {}: no moving backgrounds, no blinking caret.", on_off(on)))
            }
            "sticky" => {
                a.sticky_keys = on;
                ("sticky keys".into(), format!("Sticky keys {}.", on_off(on)))
            }
            "echo" => {
                a.typing_echo = on;
                ("typing echo".into(), format!("Typing echo {}.", on_off(on)))
            }
            "braille" => {
                a.braille = on;
                ("braille display".into(), format!("Braille output {}. {}", on_off(on), self.port.braille_status()))
            }
            "grade2" => {
                a.braille_contracted = on;
                ("braille grade".into(), format!("Braille is now {}.", if on { "contracted (grade 2)" } else { "uncontracted (grade 1)" }))
            }
            "slow" => {
                let i = (v.max(0) as usize).min(SLOW_KEYS.len() - 1);
                a.slow_keys = i;
                let ms = SLOW_KEYS[i];
                (format!("slow keys {ms} ms"), if ms == 0 { "Slow keys off: every key counts at once.".to_string() } else { format!("Slow keys: a key counts after it was held {ms} milliseconds.") })
            }
            _ => return,
        };
        match self.port.save(&a) {
            Ok(()) => {
                self.port.audit("settings.accessibility", &what);
                let warn = key == "reader" && on && !self.port.voice_ready();
                self.kit.say(said, !warn);
            }
            Err(e) => self.kit.say(e, false),
        }
    }

    /// The chat tools of the page.
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("accessibility_status", "Say which accessibility choices are on for the person who is signed in.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("accessibility_set", "Switch one accessibility choice (screen reader, high contrast, large pointer, focus ring, reduced motion, sticky keys, slow keys); the person is asked.", "{\"type\":\"object\",\"properties\":{\"option\":{\"type\":\"string\"},\"on\":{\"type\":\"boolean\"}},\"required\":[\"option\"]}", true),
        ]
    }
}

impl SettingsPanel for AccessPanel {
    fn id(&self) -> &'static str {
        "accessibility"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["screenreader", "access"]
    }
    fn title(&self) -> String {
        "Accessibility".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "accessibility screen reader speak voice blind low vision high contrast text size bigger large pointer cursor focus ring motion animation sticky keys slow keys tremor mouse keyboard only"
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "AccessPort"
    }
    fn summary(&self) -> Option<String> {
        let a = self.port.get();
        let n = [a.screen_reader, a.high_contrast, a.large_pointer, a.big_ring, a.reduce_motion, a.sticky_keys, a.slow_keys > 0].iter().filter(|b| **b).count();
        Some(if n == 0 { "nothing switched on".to_string() } else { format!("{n} switched on") })
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        AccessPanel::specs()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v),
            Ev::Button(b) if b == "test" => match self.port.speak_test() {
                Ok(()) => self.kit.say("Speaking a test sentence.", true),
                Err(e) => self.kit.say(format!("The voice could not speak: {e}"), false),
            },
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
