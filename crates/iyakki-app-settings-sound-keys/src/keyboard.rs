//! Settings, Keyboard: the input profile (Mac or PC), function keys and the Touch Bar, key repeat, ISO layout and the Option and Command swap, the
//! trackpad (tap, natural scrolling, three-finger drag, the Home swipe), scrolling (speed, direction, smoothness, momentum) and the pointer speed of a
//! mouse and a touchpad, plus what the machine says (the last key, the Apple driver, backlights, touch screens) and the keys IYAKKI reacts to.
//! An administrator changes them; a change is saved and applied at once through [`KeyboardPort`].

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
use crate::ports::KeyboardPort;
use crate::{AREA, KEYBOARD_GROUP};

const PROFILE: [&str; 3] = ["Automatic", "Mac", "PC"];
const FN_MODE: [&str; 4] = ["Not changed (the kernel's setting)", "Media keys first (Fn + F-key gives F1 to F12)", "F-keys first (Fn + F-key gives the media key)", "Automatic (the keyboard decides)"];
const TOUCHBAR: [&str; 4] = ["Default: IYAKKI strip where the display works, the keys otherwise", "IYAKKI strip (the keys come back if it cannot be used)", "The firmware's keys only (Esc, F-keys or media keys; Fn switches)", "Off (dark)"];
const STRIPS: [&str; 8] = ["All four", "System, recent", "System, assistant", "System, recent, assistant", "System", "Recent", "Assistant", "App"];
const FLIP: [&str; 4] = ["As is", "Mirrored along the bar", "Mirrored across", "Both"];
const OSK_BUTTON: [&str; 3] = ["Automatic (only with a touch screen)", "Always", "Never"];
const TRI: [&str; 3] = ["Not changed", "On", "Off"];
const FINGERS: [&str; 2] = ["2 fingers", "3 fingers"];
const SPEEDS_WHEEL: [u32; 6] = [1, 2, 3, 5, 8, 10];
const DELAYS: [u32; 7] = [0, 200, 300, 400, 500, 700, 1000];
const RATES: [u32; 6] = [0, 10, 15, 20, 30, 40];
/// The scroll test (F-SDK-4300): how many numbered rows, how many show at once, and the section it follows ("Scrolling", the fourth).
const SCROLL_TEST_ROWS: usize = 60;
const SCROLL_TEST_WINDOW: usize = 6;
const SCROLLING_SECTION: usize = 3;

pub struct KeyboardPanel {
    port: Box<dyn KeyboardPort>,
    kit: Kit,
}

fn lines_of(v: &[u32], unit: &str, zero: &str) -> Vec<String> {
    v.iter().map(|n| if *n == 0 { zero.to_string() } else if unit == "line" { format!("{n} line{}", if *n == 1 { "" } else { "s" }) } else { format!("{n} {unit}") }).collect()
}

impl KeyboardPanel {
    pub fn new(port: Box<dyn KeyboardPort>) -> KeyboardPanel {
        let mut p = KeyboardPanel { port, kit: Kit::new() };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn at(&self, key: &str) -> usize {
        self.port.get(key).max(0) as usize
    }

    fn on(&self, key: &str) -> bool {
        self.port.get(key) != 0
    }

    fn sync(&mut self) {
        let admin = self.port.is_admin();
        let g = |key: &str| self.at(key);
        let sw = |k: &str, l: &str, h: &str| Spec::switch(k, l, h, self.on(k)).when(admin);
        let ch = |k: &str, l: &str, h: &str, o: &[&str]| Spec::choice(k, l, h, o, g(k)).when(admin);
        let sl = |k: &str, l: &str, h: &str, lo: i64, hi: i64, st: i64| Spec::slider(k, l, h, lo, hi, st, "%", self.port.get(k)).when(admin);
        let wheel: Vec<String> = lines_of(&SPEEDS_WHEEL, "line", "");
        let delays = lines_of(&DELAYS, "ms", "The kernel's own");
        let rates = lines_of(&RATES, "per second", "The kernel's own");
        let sections = vec![
            Section::new("Input profile", vec![ch("profile", "Input profile", "Automatic uses Mac when an Apple keyboard or trackpad is found. Mac: Command is the shortcut key. PC: Ctrl+C copies.", &PROFILE)]),
            Section::new("Function keys", vec![ch("fn_mode", "Function keys", "What the top row sends first. Example: media keys first makes F10 mute; hold Fn for F10.", &FN_MODE)]),
            Section::new("Trackpad", vec![
                sw("tap", "Tap to click", "A short tap is a click; two fingers tapped is a right click."),
                sw("natural", "Natural scrolling (trackpad)", "The page follows your fingers like a phone."),
                sw("drag3", "Three-finger drag", "Three fingers moving hold the button and drag; lift a finger to drop."),
                sw("swipe", "Home swipe between groups", "Swipe sideways on the trackpad while Home is shown."),
                sw("touch_swipe", "Two and three fingers swipe on a touch screen", "Two or three fingers moving sideways on a touch screen turn the groups of Home (one finger always does)."),
                Spec::choice("swipe_fingers", "Home swipe fingers", "Three-finger drag wins when it is on.", &FINGERS, usize::from(self.port.get("swipe_fingers") == 3)).when(admin),
            ]),
            Section::new("Scrolling", vec![
                sw("smooth", "Smooth scrolling", "The page glides instead of jumping a line at a time."),
                sw("momentum", "Trackpad momentum", "The page goes on a little after your fingers lift."),
                sw("wheel_natural", "Natural mouse wheel", "Rolling towards you moves the page up; off is the traditional way."),
                sl("scroll_speed", "Scroll speed", "How far a scroll moves.", 50, 300, 25),
                Spec::choices("wheel_lines", "Mouse wheel click", "How many lines one click moves.", wheel, g("wheel_lines")).when(admin),
            ]),
            Section::new("Pointer speed", vec![
                sl("mouse_speed", "Mouse speed", "25 to 300 percent. Example: a 4K screen may want 200.", 25, 300, 5),
                sl("pad_speed", "Touchpad speed", "25 to 300 percent.", 25, 300, 5),
            ]),
            Section::new("Touch Bar", vec![
                ch("touchbar", "Touch Bar", "What the Touch Bar shows. Example: IYAKKI strip shows system, recent apps and the assistant.", &TOUCHBAR),
                ch("strips", "Touch Bar strips", "Which strips the Touch Bar cycles through.", &STRIPS),
                ch("flip", "Touch Bar picture flip", "If the picture looks mirrored.", &FLIP),
            ]),
            // F-SDK-2462: 0 Automatic, 1 Always, 2 Never (the setting `osk_button`: "", "on", "off")
            Section::new("On-screen keyboard", vec![ch("osk_button", "Show the on-screen keyboard button", "Automatic shows the small button only on a computer with a touch screen. F3 opens the keyboard whatever is chosen.", &OSK_BUTTON)]),
            Section::new("Layout", vec![
                ch("iso", "ISO layout", "Fixes a swapped ~ and < key. A keyboard plugged in later may need to be plugged in again.", &TRI),
                ch("swap", "Option and Command swapped", "Exchanges Option and Command in the keyboard driver.", &TRI),
            ]),
            Section::new("Key repeat", vec![
                Spec::choices("repeat_delay", "Delay", "How long a key is held before it repeats.", delays, g("repeat_delay")).when(admin),
                Spec::choices("repeat_rate", "Rate", "How fast it repeats.", rates, g("repeat_rate")).when(admin),
            ]),
        ];
        self.kit.set(sections);
        // F-SDK-4300: the scroll test, under the Scrolling rows (the section index below): a tall list of numbered rows in a window of
        // its own, so the person tries a change of the scroll settings right where they made it (the older page's words). The kit's
        // nested-scroll rule gives it the wheel and the drag over it; the rest scrolls the page.
        let rows = (1..=SCROLL_TEST_ROWS).map(|n| format!("Scroll test row {n}")).collect();
        self.kit.set_inner_list(SCROLLING_SECTION, "Scroll test: roll the wheel or use two fingers here", rows, SCROLL_TEST_WINDOW);
        self.kit.set_buttons(vec![
            Btn::new("reset_pointer", "Reset pointer to the profile's defaults", false).when(admin),
            Btn::new("brightness", "Test the screen brightness", false).when(admin),
            Btn::new("light", "Test the keyboard light", false).when(admin),
            Btn::new("probe", "Probe the touch screen", false).when(admin),
            Btn::new("touchreset", "Reset the touch screen", false).when(admin),
            Btn::new("sound", "Play a test sound", false).when(admin),
        ]);
        self.kit.lead = self.port.info().into_iter().map(|r| (format!("{}: {}", r.label, r.value), if r.warn { Tone::Warn } else { Tone::Neutral })).collect();
        let mut tail = vec![("Keys IYAKKI reacts to:".to_string(), Tone::Neutral)];
        tail.extend(self.port.keys_table().into_iter().map(|(k, a)| (format!("{k}: {a}"), Tone::Neutral)));
        self.kit.tail = tail;
    }

    /// The words the page says for one choice, and the audit line.
    fn describe(&self, key: &str, v: i64) -> (String, String) {
        let label = self.kit.sections().iter().flat_map(|s| s.specs.iter()).find(|s| s.key == key);
        let name = label.map(|s| s.label.clone()).unwrap_or_else(|| key.to_string());
        let shown = match label.map(|s| &s.kind) {
            Some(crate::kit::Kind::Choice(o)) => o.get(v.max(0) as usize).cloned().unwrap_or_default(),
            Some(crate::kit::Kind::Switch) => if v != 0 { "on" } else { "off" }.to_string(),
            _ => v.to_string(),
        };
        (name.clone(), format!("{name}={shown}"))
    }

    fn change(&mut self, key: &str, v: i64) {
        if !self.port.is_admin() {
            return self.kit.say("Only administrators change the keyboard settings.", false);
        }
        let value = if key == "swipe_fingers" { v + 2 } else { v };
        let (name, what) = self.describe(key, v);
        match self.port.set(key, value) {
            Ok(m) => {
                self.port.audit("settings.keyboard", &what);
                let shown = what.split_once('=').map(|x| x.1.to_string()).unwrap_or_default();
                self.kit.say(if m.is_empty() { format!("{name}: {shown}.") } else { m }, true);
            }
            Err(e) => {
                // saved but not applied: the choice is kept, so it is logged as a change
                if e.starts_with("Saved, but") {
                    self.port.audit("settings.keyboard", &what);
                }
                self.kit.say(e, false);
            }
        }
    }

    fn button(&mut self, id: &str) {
        if !self.port.is_admin() {
            return self.kit.say("Only administrators change the keyboard settings.", false);
        }
        let r = if id == "reset_pointer" { self.port.reset_pointer() } else { self.port.run(id) };
        if r.is_ok() {
            match id {
                "probe" => self.port.audit("settings.touch.probe", "step"),
                "touchreset" => self.port.audit("settings.touch.reset", "ladder: re-open, HID rebind, bus reset, module reload"),
                "sound" => self.port.audit("settings.sound.test", "keyboard page"),
                "reset_pointer" => self.port.audit("settings.keyboard", "pointer defaults"),
                _ => {}
            }
        }
        self.kit.result(r);
    }

    /// The chat tools of the page (the names the assistant has today).
    pub fn specs() -> Vec<ToolSpec> {
        let empty = "{\"type\":\"object\",\"properties\":{}}";
        vec![
            ToolSpec::new("keyboard_status", "Say the keyboard, trackpad, scrolling and key repeat settings.", empty, false),
            ToolSpec::new("keyboard_set", "Change one keyboard setting (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"setting\":{\"type\":\"string\"},\"value\":{\"type\":\"string\"}},\"required\":[\"setting\",\"value\"]}", true),
            ToolSpec::new("pointer_speed_status", "Say the mouse and touchpad speed.", empty, false),
            ToolSpec::new("pointer_speed_set", "Set the mouse or touchpad speed, 25 to 300 percent (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"mouse\":{\"type\":\"integer\"},\"touchpad\":{\"type\":\"integer\"}}}", true),
        ]
    }
}

impl SettingsPanel for KeyboardPanel {
    fn id(&self) -> &'static str {
        "keyboard"
    }
    fn title(&self) -> String {
        "Keyboard".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    /// The old screen lists Keyboard under Devices, with Bluetooth.
    fn group(&self) -> &'static str {
        KEYBOARD_GROUP
    }
    fn keywords(&self) -> &'static str {
        "keyboard fn function keys media keys volume brightness backlight apple macbook touch bar f1 f12 repeat rate delay layout iso option command swap key codes pointer mouse cursor sensitivity trackpad touchpad scroll scrolling wheel speed faster slower fast slow smooth momentum natural direction"
    }
    fn gate(&self) -> Gate {
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "KeyboardPort"
    }
    fn summary(&self) -> Option<String> {
        Some(format!("{} profile", PROFILE[self.at("profile").min(2)]))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        KeyboardPanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: what the machine says, the two pointer speeds and a change of them in percent (through the page's own `change`: same right, same audit
    /// line; outside 25 to 300 is refused, not clamped). Every other keyboard setting is a choice with words of its own, set by the core's own tool.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "keyboard_status" => {
                let mut out: Vec<String> = self.port.info().into_iter().map(|r| format!("{}: {}", r.label, r.value)).collect();
                out.push(format!("Scroll speed: {}%. Mouse speed: {}%. Touchpad speed: {}%.", self.port.get("scroll_speed"), self.port.get("mouse_speed"), self.port.get("pad_speed")));
                Ok(out.join("\n"))
            }
            "pointer_speed_status" => Ok(format!("Mouse speed: {}%. Touchpad speed: {}%.", self.port.get("mouse_speed"), self.port.get("pad_speed"))),
            "pointer_speed_set" => {
                if !self.port.is_admin() {
                    return Err("Only administrators change the keyboard settings.".into());
                }
                let a = Args::parse(args_json)?;
                let (mouse, pad) = (a.num("mouse"), a.num("touchpad"));
                if mouse.is_none() && pad.is_none() {
                    return Err("Say mouse and/or touchpad, in percent (25 to 300).".into());
                }
                let mut todo: Vec<(&str, i64)> = Vec::new();
                for (key, v) in [("mouse_speed", mouse), ("pad_speed", pad)] {
                    if let Some(v) = v {
                        if v.fract() != 0.0 || !(25.0..=300.0).contains(&v) {
                            return Err("The speed goes from 25 to 300 percent.".into());
                        }
                        if self.port.get(key) != v as i64 {
                            todo.push((key, v as i64));
                        }
                    }
                }
                if todo.is_empty() {
                    return Ok("The speeds are already like that.".into());
                }
                for (key, v) in todo {
                    self.kit.clear_status();
                    self.change(key, v);
                    if let Some((t, false)) = self.kit.status() {
                        return Err(t.to_string());
                    }
                }
                self.sync();
                Ok(format!("Mouse speed: {}%. Touchpad speed: {}%.", self.port.get("mouse_speed"), self.port.get("pad_speed")))
            }
            "keyboard_set" => Err("Each keyboard setting is a choice with words of its own on the page; the core's own tool of the same name sets it by name.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v),
            Ev::Button(b) => self.button(&b),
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
