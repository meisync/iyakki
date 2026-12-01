//! Settings -> Keyboard and function keys: how the top row of an Apple keyboard behaves (media keys first or F-keys first),
//! ISO layout and Option/Command swap, key repeat, the controls the media keys drive (screen and keyboard backlights, sound),
//! a test button for each, the last unusual keys pressed (to find a key's code) and the table of keys IYAKKI reacts to.
//!
//! The choices are the machine's (administrators), kept in the settings file (`keyboard`) and written to the kernel at once and
//! again at every start (`iyakki_agent::keyboard`, `Shell::fn_sync_keyboard`). Nothing here runs a program.

use crate::safeclamp::SafeClamp;
use super::*;
use super::super::settings_device_port::{KeyboardPort, SoundPort};
use crate::fnkeys;
use iyakki_shared::inputprofile;
use iyakki_shared::keyboard::{self, KeyboardSettings};

/// The Keyboard page's own state. The kernel's files are the core's: every light, driver and touch screen is asked of the core (F-SDK-1820).
#[derive(Default)]
pub(super) struct KbdPanel {
    /// In a test: this page's core answers from a made-up kernel tree for as long as the page lives.
    #[cfg(test)]
    pub(super) _test_roots: Option<crate::testkit::roots::Guard>,
    /// The Scroll test: a tall list to feel the scrolling choices on.
    pub(super) test: crate::scrolllist::ScrollList,
}

/// The Scroll test's scroll bar, and how many rows it holds.
pub(super) const KBD_TEST_BAR: usize = 9720;
const TEST_ROWS: usize = 120;
/// The most the Scroll speed button goes to, and the steps it cycles through (percent).
const SPEEDS: [u32; 7] = [50, 75, 100, 150, 200, 250, 300];
const WHEEL_LINES: [u32; 6] = [1, 2, 3, 5, 8, 10];

/// The delays and rates the buttons cycle through (0 = the kernel's own).
const DELAYS: [u32; 7] = [0, 200, 300, 400, 500, 700, 1000];
const RATES: [u32; 6] = [0, 10, 15, 20, 30, 40];

fn next_in(list: &[u32], cur: u32) -> u32 {
    list.iter().position(|v| *v == cur).map(|i| list[(i + 1) % list.len()]).unwrap_or(list[0])
}

/// The named speeds `{`/`}` and `<`/`>` jump between; `[` `]` and `,` `.` step by 5 %.
pub(crate) const POINTER_PRESETS: [u32; 8] = [25, 50, 75, 100, 150, 200, 250, 300];

/// The next pointer speed: `up` or down by one step of 5 %, or to the next preset (wrapping from the end to the other end).
/// Always inside 25..=300 and a multiple of 5 when it started as one.
pub(crate) fn pointer_next(now: u32, up: bool, preset: bool) -> u32 {
    let (lo, hi) = keyboard::POINTER_SPEED_RANGE;
    let now = now.clamp_safe(lo, hi);
    if preset {
        return if up { POINTER_PRESETS.iter().copied().find(|v| *v > now).unwrap_or(POINTER_PRESETS[0]) } else { POINTER_PRESETS.iter().rev().copied().find(|v| *v < now).unwrap_or(POINTER_PRESETS[POINTER_PRESETS.len() - 1]) };
    }
    let step = keyboard::POINTER_SPEED_STEP;
    if up { (now / step * step + step).min(hi) } else { (now.div_ceil(step) * step).saturating_sub(step).max(lo) }
}

fn mode_label(m: &str) -> &'static str {
    match m {
        "media" => "media keys first (Fn + F-key gives F1 to F12)",
        "fkeys" => "F-keys first (Fn + F-key gives the media key)",
        "auto" => "automatic (the keyboard decides)",
        _ => "not changed (the kernel's setting)",
    }
}

fn touchbar_label(m: &str) -> &'static str {
    match m {
        "off" => "off (dark)",
        "keys" => "the firmware's keys only (Esc, F-keys or media keys; Fn switches)",
        "strip" => "IYAKKI strip (the keys come back if it cannot be used)",
        _ => "default: IYAKKI strip where the display works, the keys otherwise",
    }
}

/// The sets of strips the button cycles through ("" list = all four).
const STRIP_SETS: [&[&str]; 8] = [&[], &["system", "recent"], &["system", "ai"], &["system", "recent", "ai"], &["system"], &["recent"], &["ai"], &["app"]];

fn tri(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "on",
        Some(false) => "off",
        None => "not changed",
    }
}

/// Put the saved keyboard choices to work now: key repeat, trackpad tap, scrolling, the input profile and the Apple driver. The Keyboard page and the
/// assistant's keyboard tools both end here, so a change made by chat is applied exactly as one made on the page.
pub(crate) fn apply_keyboard(k: &KeyboardSettings) -> Result<(), String> {
    live_input_apply(k);
    // the Apple drivers are written by the core, for an administrator, with an audit line (the saved choices go as data, never a path)
    let saved = serde_json::to_string(k).map_err(|e| e.to_string())?;
    crate::host().apple_keyboard_apply(&saved).map(|_| ())
}

/// The live input part of [`apply_keyboard`]: what the engine's keyboard tools reach through `iyakki_chatrun::live_input` in a program with an input layer.
pub(crate) fn live_input_apply(k: &KeyboardSettings) {
    // unit tests drive the Keyboard page on their own threads: unless a test asks for the live input layer (and holds the input lock), the
    // process-wide input state (key repeat, touchpad, speeds, scrolling, profile) is left alone, so those tests share nothing and need no lock
    #[cfg(test)]
    let live = LIVE_INPUT.with(|l| l.get());
    #[cfg(not(test))]
    let live = true;
    if live {
        if let Some((d, p)) = k.repeat() {
            crate::input::request_repeat(d, p);
        }
        let (tap, _) = k.trackpad();
        crate::input::request_touchpad(tap);
        crate::input::request_three_finger_drag(k.three_finger_drag_on());
        crate::input::request_home_swipe(k.home_swipe_on(), k.home_swipe_fingers_n());
        let (mouse, pad) = k.pointer_speeds();
        crate::input::request_pointer_speed(mouse, pad);
        crate::scrolleng::request_config(crate::fnkeys::scroll_config(k.scroll()));
        crate::inputprofile::apply(k);
    }
}

#[cfg(test)]
thread_local! {
    static LIVE_INPUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A test that reads the process-wide input state after the page applied a choice: holds the input lock and lets this thread's applies reach
/// the real input layer, until dropped.
#[cfg(test)]
pub(crate) struct LiveInput {
    _lock: iyakki_testkit::ProcessLock,
}

#[cfg(test)]
pub(crate) fn live_input() -> LiveInput {
    let l = iyakki_testkit::process_lock(iyakki_testkit::names::INPUT);
    LIVE_INPUT.with(|c| c.set(true));
    LiveInput { _lock: l }
}

#[cfg(test)]
impl Drop for LiveInput {
    fn drop(&mut self) {
        LIVE_INPUT.with(|c| c.set(false));
    }
}

impl SettingsApp {
    /// Use another directory for the kernel's files (tests): the core of this thread answers from it.
    #[cfg(test)]
    pub fn with_keyboard_sys(mut self, sys: std::path::PathBuf) -> SettingsApp {
        let proc = sys.parent().map(|p| p.join("proc")).unwrap_or_else(|| sys.join("proc"));
        self.kbd = KbdPanel { _test_roots: Some(crate::testkit::roots::set(proc, sys)), ..KbdPanel::default() };
        self
    }

    fn kbd_settings(p: &dyn KeyboardPort) -> KeyboardSettings {
        p.settings_get().keyboard
    }

    /// Change the saved choices, then apply them to the kernel now.
    fn kbd_update(&mut self, p: &dyn KeyboardPort, what: &str, f: impl FnOnce(&mut KeyboardSettings)) -> Option<KeyboardSettings> {
        if !self.admin(p) {
            return None;
        }
        let mut f = Some(f);
        if let Err(e) = p.settings_update(&mut |s| if let Some(f) = f.take() { f(&mut s.keyboard) }) {
            self.fail(e.message());
            return None;
        }
        p.audit("settings.keyboard", what);
        let k = Self::kbd_settings(p);
        match apply_keyboard(&k) {
            Ok(()) => Some(k),
            Err(e) => {
                self.fail(format!("Saved, but not applied now: {e}"));
                None
            }
        }
    }

    pub(super) fn handle_keyboard(&mut self, k: &Key, p: &dyn KeyboardPort) {
        let cur = Self::kbd_settings(p);
        let st = p.apple_state();
        let driver = st.driver || st.spi;
        match k {
            Key::Up => self.sel[self.tab] = self.sel[self.tab].saturating_sub(1),
            Key::Down => self.sel[self.tab] = (self.sel[self.tab] + 1).min(fnkeys::KEYS.len().saturating_sub(1)),
            Key::Char('v') => {
                let next = inputprofile::next_choice(&cur.profile);
                if self.kbd_update(p, &format!("profile={}", inputprofile::label(next)), |s| s.profile = next.to_string()).is_some() {
                    self.ok(format!("Input profile: {}. {}", inputprofile::label(next), crate::inputprofile::status_line()));
                }
            }
            Key::Char('x') => {
                let profile = crate::inputprofile::resolved();
                let name = if profile == inputprofile::Resolved::Mac { "Mac" } else { "PC" };
                if self.kbd_update(p, &format!("pointer defaults={name}"), |s| s.reset_pointer(profile)).is_some() {
                    self.ok(format!("Pointer choices are back to the {name} profile's defaults (trackpad natural, tap to click, wheel classic, speed 100%)."));
                }
            }
            Key::Char('f') => {
                let next = match cur.fn_mode.as_str() {
                    "" => "media",
                    "media" => "fkeys",
                    "fkeys" => "auto",
                    _ => "",
                };
                if self.kbd_update(p, &format!("fn_mode={next}"), |s| s.fn_mode = next.to_string()).is_some() {
                    let tail = if driver { "" } else { " (no Apple keyboard driver is loaded here; it is applied when one appears)" };
                    self.ok(format!("Function keys: {}{tail}.", mode_label(next)));
                }
            }
            Key::Char('u') => {
                let next = match cur.touchbar.as_str() {
                    "" => "strip",
                    "strip" => "keys",
                    "keys" => "off",
                    _ => "",
                };
                if self.kbd_update(p, &format!("touchbar={next}"), |s| s.touchbar = next.to_string()).is_some() {
                    self.ok(format!("Touch Bar: {}.", touchbar_label(next)));
                }
            }
            Key::Char('e') => {
                let at = STRIP_SETS.iter().position(|set| set.iter().map(|x| x.to_string()).collect::<Vec<_>>() == cur.touchbar_strips).map_or(0, |i| (i + 1) % STRIP_SETS.len());
                let next: Vec<String> = STRIP_SETS[at].iter().map(|x| x.to_string()).collect();
                let name = if next.is_empty() { "all four".to_string() } else { next.join(", ") };
                if self.kbd_update(p, &format!("touchbar_strips={name}"), |s| s.touchbar_strips = next.clone()).is_some() {
                    self.ok(format!("Touch Bar strips: {name}."));
                }
            }
            Key::Char('l') => {
                let next = (cur.touchbar_flip + 1) % 4;
                if self.kbd_update(p, &format!("touchbar_flip={next}"), |s| s.touchbar_flip = next).is_some() {
                    self.ok(format!("Touch Bar picture flip {next} (0 as is, 1 mirrored along the bar, 2 mirrored across, 3 both)."));
                }
            }
            Key::Char('i') | Key::Char('o') => {
                let iso = *k == Key::Char('i');
                let now = if iso { cur.iso_layout } else { cur.swap_opt_cmd };
                let next = match now {
                    None => Some(true),
                    Some(true) => Some(false),
                    Some(false) => None,
                };
                let name = if iso { "ISO layout" } else { "Option and Command swapped" };
                if self.kbd_update(p, &format!("{name}={}", tri(next)), |s| if iso { s.iso_layout = next } else { s.swap_opt_cmd = next }).is_some() {
                    self.ok(format!("{name}: {}. A keyboard plugged in later may need to be plugged in again.", tri(next)));
                }
            }
            Key::Char('p') | Key::Char('n') => {
                let tap = *k == Key::Char('p');
                let (t, n) = cur.trackpad();
                let next = !(if tap { t } else { n });
                let name = if tap { "Trackpad tap to click" } else { "Trackpad natural scrolling" };
                if self.kbd_update(p, &format!("{name}={}", if next { "on" } else { "off" }), |s| if tap { s.trackpad_tap = Some(next) } else { s.trackpad_natural = Some(next) }).is_some() {
                    self.ok(format!("{name}: {}.", if next { "on" } else { "off" }));
                }
            }
            Key::Char('j') => {
                let next = !cur.three_finger_drag_on();
                if self.kbd_update(p, &format!("Trackpad three-finger drag={}", if next { "on" } else { "off" }), |s| s.three_finger_drag = Some(next)).is_some() {
                    self.ok(format!("Trackpad three-finger drag: {}. {}", if next { "on" } else { "off" }, if next { "Three fingers moving hold the button and drag; lift a finger to drop." } else { "Three fingers do nothing." }));
                }
            }
            Key::Char('a') => {
                let next = !cur.home_swipe_on();
                if self.kbd_update(p, &format!("Home swipe={}", if next { "on" } else { "off" }), |s| s.home_swipe = Some(next)).is_some() {
                    self.ok(format!("Home swipe between groups: {}. {}", if next { "on" } else { "off" }, if next { "Swipe sideways on the trackpad (or a finger on a touch screen) while Home is shown." } else { "Swiping does nothing." }));
                }
            }
            Key::Char('c') => {
                let next = if cur.home_swipe_fingers_n() == 3 { 2 } else { 3 };
                if self.kbd_update(p, &format!("Home swipe fingers={next}"), |s| s.home_swipe_fingers = next).is_some() {
                    self.ok(format!("Home swipe: {next} fingers on a touchpad.{}", if next == 3 && cur.three_finger_drag_on() { " Three-finger drag is on, so it wins; use two fingers or turn the drag off." } else { "" }));
                }
            }
            Key::Char('w') | Key::Char('g') => {
                let wheel = *k == Key::Char('w');
                let now = cur.wheel_natural.unwrap_or(false);
                let next = !now;
                if wheel {
                    if self.kbd_update(p, &format!("wheel_natural={}", if next { "on" } else { "off" }), |s| s.wheel_natural = Some(next)).is_some() {
                        self.ok(format!("Mouse wheel direction: {}.", if next { "natural (rolling towards you moves the page up)" } else { "traditional (rolling away from you moves the page up)" }));
                    }
                } else {
                    let m = cur.scroll().smooth;
                    if self.kbd_update(p, &format!("scroll_smooth={}", if m { "off" } else { "on" }), |s| s.scroll_smooth = Some(!m)).is_some() {
                        self.ok(format!("Smooth scrolling: {}.", if m { "off" } else { "on" }));
                    }
                }
            }
            Key::Char('s') | Key::Char('y') => {
                let speed = *k == Key::Char('s');
                if speed {
                    let now = cur.scroll().speed_pct;
                    let next = SPEEDS.iter().copied().find(|v| *v > now).unwrap_or(SPEEDS[0]);
                    if self.kbd_update(p, &format!("scroll_speed_pct={next}"), |s| s.scroll_speed_pct = next).is_some() {
                        self.ok(format!("Scroll speed: {next}%."));
                    }
                } else {
                    let now = cur.scroll().wheel_lines;
                    let next = WHEEL_LINES.iter().copied().find(|v| *v > now).unwrap_or(WHEEL_LINES[0]);
                    if self.kbd_update(p, &format!("wheel_lines={next}"), |s| s.wheel_lines = next).is_some() {
                        self.ok(format!("A mouse wheel click moves {next} line{}.", if next == 1 { "" } else { "s" }));
                    }
                }
            }
            Key::Char(c @ ('[' | ']' | '{' | '}' | ',' | '.' | '<' | '>')) => {
                let pad = matches!(c, ',' | '.' | '<' | '>');
                let (up, preset) = (matches!(c, ']' | '}' | '.' | '>'), matches!(c, '{' | '}' | '<' | '>'));
                let (mouse, touch) = cur.pointer_speeds();
                let next = pointer_next(if pad { touch } else { mouse }, up, preset);
                let (name, key) = if pad { ("Touchpad speed", "touchpad_speed_pct") } else { ("Mouse speed", "pointer_speed_pct") };
                if self.kbd_update(p, &format!("{key}={next}"), |s| if pad { s.touchpad_speed_pct = next } else { s.pointer_speed_pct = next }).is_some() {
                    self.ok(format!("{name}: {next}%."));
                }
            }
            Key::Char('m') => {
                let m = cur.scroll().momentum;
                if self.kbd_update(p, &format!("scroll_momentum={}", if m { "off" } else { "on" }), |s| s.scroll_momentum = Some(!m)).is_some() {
                    self.ok(format!("Trackpad momentum: {}.", if m { "off" } else { "on" }));
                }
            }
            Key::Char('d') => {
                let next = next_in(&DELAYS, cur.repeat_delay_ms);
                if self.kbd_update(p, &format!("repeat_delay={next}"), |s| s.repeat_delay_ms = next).is_some() {
                    self.ok(if next == 0 { "Key repeat delay: the kernel's own.".to_string() } else { format!("Key repeat starts after {next} ms.") });
                }
            }
            Key::Char('r') => {
                let next = next_in(&RATES, cur.repeat_rate);
                if self.kbd_update(p, &format!("repeat_rate={next}"), |s| s.repeat_rate = next).is_some() {
                    self.ok(if next == 0 { "Key repeat rate: the kernel's own.".to_string() } else { format!("Key repeat: {next} per second.") });
                }
            }
            Key::Char('b') => {
                if !self.admin(p) {
                    return;
                }
                self.start("testing the screen brightness", move || JobOut::Msg(crate::host().backlight_test(iyakki_core_api::LightKind::Panel)));
            }
            Key::Char('h') => {
                if !self.admin(p) {
                    return;
                }
                let level = p.touch_next_level();
                p.audit("settings.touch.probe", &format!("step {level}"));
                let job = p.touch_probe_job(level);
                self.start("probing the touch screen", move || JobOut::Msg(Ok(job())));
            }
            Key::Char('z') => {
                if !self.admin(p) {
                    return;
                }
                p.audit("settings.touch.reset", "ladder: re-open, HID rebind, bus reset, module reload");
                let job = p.touch_reset_job();
                self.start("resetting the touch screen (touch it now and then)", move || JobOut::Msg(Ok(job())));
            }
            Key::Char('k') => {
                if !self.admin(p) {
                    return;
                }
                match crate::host().backlight_test(iyakki_core_api::LightKind::Keyboard) {
                    Ok(m) => self.ok(m),
                    Err(e) => self.fail(e),
                }
            }
            Key::Char('t') => {
                if !self.admin(p) {
                    return;
                }
                p.audit("settings.sound.test", "keyboard page");
                let job = p.test_sound_job(None);
                self.start("playing a test sound", move || JobOut::Msg(job()));
            }
            _ => {}
        }
    }

    /// One line under a row: what the control does, with an example. None for rows without a control.
    pub(super) fn kbd_help(label: &str) -> Option<&'static str> {
        Some(match label {
            "Input profile" => "Automatic uses Mac when an Apple keyboard or trackpad is found. Mac: Command is the shortcut key (Command+C copies, Command+Left = Home). PC: Ctrl+C copies. Mac: Ctrl+Cmd+L locks, Ctrl+Cmd+Q signs out.",
            "What you will see: last key" => "The key you pressed and what IYAKKI understood, e.g. Command+C -> Copy.",
            "What you will see: last scroll" => "Which way the content moved on your last scroll, e.g. Scrolled content up (natural, trackpad).",
            "Function keys" => "What the top row sends first. Example: media keys first makes F10 mute; hold Fn for F10.",
            "Trackpad" => "Tap to click: a short tap is a click; two fingers tapped is a right click (Mac profile: Control+click too). A sideways swipe moves between the groups of Home (A turns it off, C picks two or three fingers).",
            "Scrolling" => "Natural: the page follows your fingers like a phone. Traditional: it moves the other way. Trackpad and mouse wheel are set apart. Example: the wheel is classic, the trackpad natural.",
            "Pointer speed" => "How fast the pointer moves on a mouse and on a touchpad, 25 to 300 percent. Example: a 4K screen may want 200 on the mouse. [ ] and , . step by 5; { } and < > jump between named speeds.",
            "Touch Bar" => "What the Touch Bar shows. Example: IYAKKI strip shows system, recent apps and the assistant.",
            "Touch Bar strips" => "Which strips the Touch Bar cycles through, and a picture flip if it looks mirrored.",
            "ISO layout / Option-Command swap" => "ISO fixes a swapped ~ and < key. The swap exchanges Option and Command in the keyboard driver; the Mac profile names keys by their print, so it never swaps twice.",
            "Key repeat" => "How long a key is held before it repeats, and how fast. Example: 300 ms and 20 a second.",
            _ => return None,
        })
    }

    /// (label, value, warn) rows above the table.
    pub(super) fn kbd_rows(&self, p: &dyn KeyboardPort) -> Vec<(String, String, bool)> {
        let k = Self::kbd_settings(p);
        let a = p.apple_state();
        let lights = |kind| crate::host().backlights(kind);
        let (last_key, last_scroll) = crate::inputprofile::live_rows();
        let mut v: Vec<(String, String, bool)> = vec![
            ("Input profile".into(), format!("{}: {}", inputprofile::label(&k.profile), crate::inputprofile::status_line()), false),
            ("What you will see: last key".into(), last_key, false),
            ("What you will see: last scroll".into(), last_scroll, false),
            ("Function keys".into(), mode_label(&k.fn_mode).into(), false),
        ];
        v.push((
            "Apple keyboard driver".into(),
            match (a.driver, a.spi) {
                (true, false) => format!("hid_apple loaded, fnmode {}", a.fnmode.map_or("?".to_string(), |m| m.to_string())),
                (false, true) => format!("applespi (built-in MacBook keyboard) loaded, fnmode {}", a.spi_fnmode.map_or("?".to_string(), |m| m.to_string())),
                (true, true) => format!("hid_apple fnmode {}, applespi fnmode {}", a.fnmode.map_or("?".to_string(), |m| m.to_string()), a.spi_fnmode.map_or("?".to_string(), |m| m.to_string())),
                (false, false) => "not loaded (no Apple keyboard here, or the driver is missing)".into(),
            },
            false,
        ));
        let (tap, natural) = k.trackpad();
        v.push(("Trackpad".into(), format!("tap to click {}, natural scrolling {}, three-finger drag {}, Home swipe {} ({} fingers) (a touchpad is used when the kernel shows one)", if tap { "on" } else { "off" }, if natural { "on" } else { "off" }, if k.three_finger_drag_on() { "on" } else { "off" }, if k.home_swipe_on() { "on" } else { "off" }, k.home_swipe_fingers_n()), false));
        let sc = k.scroll();
        v.push(("Scrolling".into(), format!("speed {}%, mouse wheel {} lines a click and {}, trackpad {}, smooth {}, momentum {}", sc.speed_pct, sc.wheel_lines, if sc.wheel_natural { "natural" } else { "traditional" }, if sc.pad_natural { "natural" } else { "traditional" }, if sc.smooth { "on" } else { "off" }, if sc.momentum { "on" } else { "off" }), false));
        let (mouse, touch) = k.pointer_speeds();
        v.push(("Pointer speed".into(), format!("mouse {mouse}%, touchpad {touch}% (default 100; applied as you click; a mouse and a touchpad each have a slower and a faster button)"), false));
        v.push(("Touch Bar keys".into(), if a.touchbar.is_empty() { "not found (its keys need the Mac image's Touch Bar driver)".into() } else { format!("{} device(s), mode {} (0 Esc only, 1 F-keys, 2 media keys, 3 off; the Fn key switches 1 and 2 while held)", a.touchbar.len(), a.touchbar[0].1) }, false));
        v.push(("Touch Bar".into(), touchbar_label(&k.touchbar).into(), false));
        let st = crate::touchbar::status_text();
        v.push(("Touch Bar strip".into(), if st.is_empty() { "not started (no T2 MacBook, or turned off)".into() } else { format!("{st}; display only: touching the bar works only when the kernel exposes its touch panel") }, false));
        v.push(("Touch Bar strips".into(), k.strips().join(", ") + &(if k.touchbar_flip != 0 { format!("; picture flip {}", k.touchbar_flip) } else { String::new() }), false));
        v.push(("ISO layout / Option-Command swap".into(), format!("{} / {}", tri(k.iso_layout), tri(k.swap_opt_cmd)), false));
        v.push(("Key repeat".into(), match k.repeat() {
            Some((d, p)) => format!("starts after {d} ms, every {p} ms"),
            None => "the kernel's own (250 ms, 30 per second)".into(),
        }, false));
        v.push(("Layout".into(), "US keyboard (other layouts are planned)".into(), false));
        let panels = p.touch_panel_names();
        v.push(("Touch screen".into(), match panels.len() {
            0 => "no USB touch screen listed".to_string(),
            n => format!("{n} found ({}). Touch not working right now? Click Probe touch screen: it switches the screen's USB device off and on", panels.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", ")),
        }, false));
        v.push(("Touch recovery".into(), format!("{}. Click Reset touch screen: re-opens the input, rebinds the driver, resets that one device", p.touch_recover_status()), false));
        let panel = lights(iyakki_core_api::LightKind::Panel);
        v.push(("Screen brightness".into(), match panel.first() {
            Some(l) => format!("{} {}% (steps: {})", l.name, l.percent(), fnkeys::brightness_levels(l.max).len()),
            None => format!("none: {}", fnkeys::NO_PANEL.to_lowercase()),
        }, panel.is_empty()));
        let all = lights(iyakki_core_api::LightKind::All);
        if all.len() > panel.len() || panel.len() > 1 {
            v.push(("Other backlights".into(), all.iter().filter(|l| panel.first().is_none_or(|p| p.name != l.name)).map(|l| format!("{} {}%", l.name, l.percent())).collect::<Vec<_>>().join(", "), false));
        }
        let kb = lights(iyakki_core_api::LightKind::Keyboard);
        v.push(("Keyboard light".into(), match kb.first() {
            Some(l) => format!("{} {}% (max {})", l.name, l.percent(), l.max),
            None => "none found".into(),
        }, false));
        let snd = SoundPort::sound_settings(p);
        v.push(("Sound".into(), format!("IYAKKI volume {}%{}{}", snd.volume_pct, if snd.muted { ", muted" } else { "" }, if p.sound_output_present() { "" } else { " (no sound output found)" }), false));
        let seen = fnkeys::seen();
        v.push(("Last special keys".into(), if seen.is_empty() { "press a media or Fn key to see its code here".into() } else { seen.iter().rev().map(|c| fnkeys::describe_code(*c)).collect::<Vec<_>>().join(" | ") }, false));
        v
    }

    pub(super) fn render_keyboard(&mut self, g: &mut Gfx, a: R, s: f32, p: &dyn KeyboardPort) {
        let mut y = a.y;
        // on a wide page the Scroll test sits in a column on the right; on a narrow one it goes under the rows when there is room
        let wide = a.w >= 900.0 * s;
        let rows_w = if wide { a.w * 0.62 } else { a.w };
        let mut test_bottom = a.y;
        if wide {
            let col = R::new(a.x + a.w * 0.64, a.y, a.w * 0.36, a.h);
            test_bottom = self.render_scroll_test(g, col, col.y, s, (a.h * 0.6).min(380.0 * s));
        } else {
            self.kbd.test.layout(R::new(0.0, 0.0, 0.0, 0.0), 0.0, 22.0 * s, s);
        }
        let label_w = (210.0 * s).min(rows_w * 0.38);
        for (label, value, warn) in self.kbd_rows(p) {
            if y + 24.0 * s > a.y + a.h {
                break; // a row that would run past the bottom of a short page is left out
            }
            g.text(a.x, y, 14.0 * s, MUTED, &label, Face::Sans);
            // a label wider than its column (a narrow window, big text) puts the value on the line below it
            let stacked = g.text_width(14.0 * s, &label, Face::Sans) + 10.0 * s > label_w;
            let (vx, vw) = if stacked { (a.x, rows_w) } else { (a.x + label_w, rows_w - label_w) };
            if stacked {
                y += 18.0 * s;
            }
            let lines = g.wrap(14.0 * s, &value, Face::Bold, vw);
            for (i, l) in lines.iter().take(3).enumerate() {
                g.text(vx, y + i as f32 * 18.0 * s, 14.0 * s, if warn { iyakki_uikit::ui::AMBER } else { TEXT }, l, Face::Bold);
            }
            y += 24.0 * s + if lines.len() > 1 { 18.0 * s * (lines.len().min(3) - 1) as f32 } else { 0.0 };
            if let Some(h) = Self::kbd_help(&label) {
                let hl = g.wrap(12.0 * s, h, Face::Sans, vw);
                for (i, l) in hl.iter().take(2).enumerate() {
                    g.text(vx, y - 4.0 * s + i as f32 * 15.0 * s, 12.0 * s, DIM, l, Face::Sans);
                }
                y += 15.0 * s * hl.len().min(2) as f32;
            }
        }
        y = y.max(test_bottom) + 6.0 * s; // the table starts below the column
        if !wide {
            let room = a.y + a.h - y - 90.0 * s;
            y = self.render_scroll_test(g, a, y, s, (a.h * 0.26).clamp_safe(80.0 * s, 190.0 * s).min(room));
        }
        // the rows above can fill a short page (the touch screen row): the heading is drawn only where it fits
        if y + 20.0 * s <= a.y + a.h {
            g.text(a.x, y, 14.0 * s, ACCENT, "Keys IYAKKI reacts to (Up/Down scroll)", Face::Bold);
        }
        y += 24.0 * s;
        let code_w = 250.0 * s;
        let first = self.sel[self.tab].min(fnkeys::KEYS.len().saturating_sub(1));
        for i in fnkeys::KEYS.iter().skip(first) {
            if y + 18.0 * s > a.y + a.h {
                break;
            }
            let c = g.fit(13.0 * s, &format!("{} {}", i.code, i.name), Face::Sans, code_w - 8.0 * s);
            g.text(a.x, y, 13.0 * s, DIM, &c, Face::Sans);
            let t = g.fit(13.0 * s, i.action, Face::Sans, a.w - code_w);
            g.text(a.x + code_w, y, 13.0 * s, TEXT, &t, Face::Sans);
            y += 19.0 * s;
        }
    }

    /// The Scroll test: a tall list under the scrolling rows. Returns the y below it (nothing is drawn when the page is too short).
    fn render_scroll_test(&mut self, g: &mut Gfx, a: R, y: f32, s: f32, th: f32) -> f32 {
        if th < 60.0 * s {
            self.kbd.test.layout(R::new(0.0, 0.0, 0.0, 0.0), 0.0, 22.0 * s, s);
            return y;
        }
        let title = g.fit(14.0 * s, "Scroll test: roll the wheel or use two fingers here", Face::Bold, a.w);
        g.text(a.x, y, 14.0 * s, ACCENT, &title, Face::Bold);
        let view = R::new(a.x, y + 24.0 * s, a.w, th);
        let row = 22.0 * s;
        self.kbd.test.layout(view, TEST_ROWS as f32 * row, row, s);
        g.rrect(view.x, view.y, view.w, view.h, 6.0 * s, rgb(14, 18, 34));
        let off = self.kbd.test.offset;
        g.clipped(view, |g| {
            let first = (off / row).floor() as usize;
            for i in first..TEST_ROWS.min(first + (view.h / row).ceil() as usize + 2) {
                let ry = view.y + i as f32 * row - off;
                let (c, bold) = if i % 10 == 0 { (ACCENT, Face::Bold) } else { (TEXT, Face::Sans) };
                g.text(view.x + 10.0 * s, ry + 3.0 * s, 13.0 * s, c, &format!("Row {} of {}", i + 1, TEST_ROWS), bold);
            }
        });
        self.kbd.test.draw_bar(g, s, KBD_TEST_BAR, ACCENT);
        view.y + th + 14.0 * s
    }

    /// The Scroll test's pointer events (wheel notches, the scroll bar). True when it took the event.
    pub(super) fn kbd_test_event(&mut self, ev: &Event) -> bool {
        match ev {
            Event::Scroll(_) => {
                self.kbd.test.pointer = Some(self.mouse);
                self.kbd.test.event(ev, KBD_TEST_BAR)
            }
            Event::MouseMove(..) | Event::MouseUp(..) => self.kbd.test.event(ev, KBD_TEST_BAR),
            Event::AreaAt(id, ..) if *id == KBD_TEST_BAR => self.kbd.test.event(ev, KBD_TEST_BAR),
            _ => false,
        }
    }

    /// A smooth scroll step over the Scroll test.
    pub(super) fn kbd_test_px(&mut self, px: i32) -> bool {
        self.kbd.test.pointer = Some(self.mouse);
        self.kbd.test.wheel_px(px)
    }

    pub(super) fn keyboard_buttons(&self) -> Vec<Btn> {
        let (acc, mut_) = (ACCENT, TEXT);
        vec![("Input profile", acc, 'v'), ("Reset to profile defaults", mut_, 'x'), ("Function keys", acc, 'f'), ("Touch Bar", acc, 'u'), ("Touch Bar strips", mut_, 'e'), ("Touch Bar flip", mut_, 'l'), ("ISO layout", mut_, 'i'), ("Swap Option/Cmd", mut_, 'o'), ("Repeat delay", mut_, 'd'), ("Repeat rate", mut_, 'r'), ("Trackpad tap", mut_, 'p'), ("Trackpad scroll", mut_, 'n'), ("Three-finger drag", mut_, 'j'), ("Home swipe", mut_, 'a'), ("Home swipe fingers", mut_, 'c'), ("Mouse slower", acc, '['), ("Mouse faster", acc, ']'), ("Mouse speed preset", mut_, '}'), ("Touchpad slower", mut_, ','), ("Touchpad faster", mut_, '.'), ("Touchpad speed preset", mut_, '>'), ("Scroll speed", mut_, 's'), ("Wheel lines", mut_, 'y'), ("Wheel direction", mut_, 'w'), ("Smooth scrolling", mut_, 'g'), ("Momentum", mut_, 'm'), ("Probe touch screen", acc, 'h'), ("Reset touch screen", acc, 'z'), ("Test screen", acc, 'b'), ("Test keyboard light", mut_, 'k'), ("Test sound", mut_, 't')]
    }
}
