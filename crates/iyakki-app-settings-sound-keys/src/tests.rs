//! The tests of the `sound-keys` area: the area rules (wave 0), then each panel over its in-memory fake: a change saves and is audited, a person who is
//! not an administrator is turned away, a busy test or an error is shown, the Bluetooth form and the T2 question work with the keyboard, and every page
//! draws inside the pane at five sizes with every control named.

use std::collections::HashSet;

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{Canvas, Role};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::ports::*;
use super::*;

const SIZES: [(u32, u32); 5] = [(320, 568), (360, 740), (800, 480), (1280, 720), (1920, 1080)];

/// A panel as an app, so the SDK host drives it exactly as the Settings host will.
struct PanelApp(Box<dyn SettingsPanel>);

impl UiApp for PanelApp {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        self.0.view(c, cx)
    }
}

fn host(p: Box<dyn SettingsPanel>, w: u32, h: u32) -> Host<PanelApp> {
    Host::new(PanelApp(p), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()))
}

fn action_of(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control named {name}"))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn act(h: &mut Host<PanelApp>, name: &str) {
    let l = h.record();
    let a = action_of(&l, name);
    h.event(&UiEvent::Action(a));
}

fn says(h: &mut Host<PanelApp>, part: &str) -> bool {
    h.record().texts().iter().any(|t| t.contains(part))
}

fn key(h: &mut Host<PanelApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn audits(m: &std::rc::Rc<std::cell::RefCell<impl HasBase>>) -> Vec<(String, String)> {
    m.borrow().base().audits.clone()
}

trait HasBase {
    fn base(&self) -> &Base;
}
macro_rules! has_base {
    ($($t:ty),*) => {$(impl HasBase for $t { fn base(&self) -> &Base { &self.base } })*};
}
has_base!(SoundMem, SysSoundsMem, KeyboardMem);

// ---- the area rules ----

#[test]
fn the_area_depends_on_the_sdk_and_on_settings_libraries_only() {
    let m = include_str!("../Cargo.toml");
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]" || l.trim() == "[dev-dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-settings-"), "a dependency besides the SDK and the settings libraries: {l}");
        }
    }
}

#[test]
fn the_area_names_its_pages_once_and_every_keyword_belongs_to_one_of_them() {
    assert!(!PAGES.is_empty() && !GROUP.is_empty() && !AREA.is_empty());
    let mut seen = HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{p} is a plain deep-link name");
    }
    for (page, _) in KEYWORDS {
        assert!(PAGES.contains(page), "keywords for {page}, which this area does not own");
    }
    assert_eq!(AREA, "sound-keys");
}

#[test]
fn the_panels_answer_for_exactly_the_pages_of_the_area_with_their_keywords_and_gates() {
    let ps = panels();
    assert_eq!(ps.len(), PAGES.len());
    for (p, page) in ps.iter().zip(PAGES) {
        assert_eq!(p.id(), *page);
        assert_eq!(p.area(), AREA);
        assert!(!p.title().is_empty() && !p.port().is_empty());
        assert_eq!(KEYWORDS.iter().find(|k| k.0 == *page).map(|k| k.1), Some(p.keywords()), "{page}: keywords are the old Tab::keywords");
        assert!(p.summary().is_some(), "{page}: a line for the Overview");
        assert_eq!(p.gate(), Gate::HARDWARE, "{page}: hidden in cloud mode with the other hardware pages");
    }
    assert_eq!(ps[0].group(), GROUP);
    assert_eq!(ps[1].group(), GROUP);
    assert_eq!(ps[2].group(), "Devices", "the old screen lists Keyboard with Bluetooth");
}

#[test]
fn the_chat_tools_keep_their_names_and_the_ones_that_change_something_ask() {
    let mut names = HashSet::new();
    for p in panels() {
        for t in p.tool_specs() {
            assert!(names.insert(t.name.clone()), "{} listed twice", t.name);
            assert_eq!(t.ask, t.name.ends_with("_set"), "{}: a tool that changes something asks, a read tool does not", t.name);
        }
    }
    for n in ["sound_card_status", "sound_card_volume_set", "sound_volume_control_set", "sound_output_status", "sound_output_set", "system_sounds_status", "system_sounds_set", "keyboard_status", "keyboard_set", "pointer_speed_set"] {
        assert!(names.contains(n), "{n}");
    }
}

#[test]
fn the_code_names_no_machine_access_and_no_colour_of_its_own() {
    for (name, code) in [("lib.rs", include_str!("lib.rs")), ("kit.rs", include_str!("kit.rs")), ("ports.rs", include_str!("ports.rs")), ("sound.rs", include_str!("sound.rs")), ("sounds.rs", include_str!("sounds.rs")), ("keyboard.rs", include_str!("keyboard.rs"))] {
        let code = code.split("#[cfg(test)]").next().unwrap();
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "\"/proc", "\"/sys", "\"/dev", ".unwrap()"] {
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
    }
}

#[test]
fn every_page_draws_inside_the_pane_at_five_sizes_with_every_control_named() {
    for (w, h) in SIZES {
        for p in panels() {
            let id = p.id();
            let mut host = host(p, w, h);
            let l = host.record();
            assert!(!l.texts().is_empty(), "{id} at {w}x{h} draws no text");
            for o in &l.ops {
                if let Op::Hit(r, hit) = o {
                    assert!(!hit.name.is_empty(), "{id} at {w}x{h}: a control without a name");
                    if hit.role != Role::Text {
                        assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5, "{id} at {w}x{h}: {} runs out of the pane ({r:?})", hit.name);
                    }
                }
            }
            assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), Flow::Back, "{id}: Esc leaves the page");
        }
    }
}

#[test]
fn a_page_taller_than_the_pane_scrolls_with_the_wheel() {
    let mut h = host(Box::new(KeyboardPanel::new(Box::new(MemKeyboard::new()))), 360, 400);
    let before = h.record();
    h.event(&UiEvent::Wheel(-6));
    assert_ne!(before.to_text(), h.record().to_text(), "the wheel moved nothing");
}

// ---- Sound ----

#[test]
fn sound_the_output_the_volume_and_the_mute_are_saved_and_audited() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    act(&mut h, "Sound output: USB: Headset \u{b7} ready");
    assert_eq!(m.0.borrow().info.output, "usb1");
    act(&mut h, "Sound output: Automatic (follows what is connected)");
    assert_eq!(m.0.borrow().info.output, "");
    act(&mut h, "Increase IYAKKI volume");
    assert_eq!(m.0.borrow().info.volume_pct, 55);
    act(&mut h, "Mute");
    assert!(m.0.borrow().info.muted);
    assert!(says(&mut h, "IYAKKI sound is muted."));
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.sound.output".to_string(), "usb1".to_string()));
    assert_eq!(a[1], ("settings.sound.output".to_string(), "automatic".to_string()));
    assert_eq!(a[2], ("settings.sound.volume".to_string(), "55".to_string()));
    assert_eq!(a[3], ("settings.sound.volume".to_string(), "muted".to_string()));
}

#[test]
fn sound_a_person_who_is_not_an_administrator_changes_nothing_of_the_machine_but_may_choose_a_microphone_and_test() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Sound output: USB: Headset \u{b7} ready");
    assert!(says(&mut h, "Only administrators can change the sound output."));
    assert_eq!(m.0.borrow().info.output, "");
    act(&mut h, "Increase IYAKKI volume");
    assert!(says(&mut h, "Only administrators can change the volume."));
    assert_eq!(m.0.borrow().info.volume_pct, 50);
    act(&mut h, "Sound mixer");
    assert!(!m.0.borrow().info.mixer);
    act(&mut h, "Send sound to Bluetooth");
    assert!(says(&mut h, "Only administrators can change where the computer's sound goes"));
    assert!(audits(&m.0).is_empty());
    act(&mut h, "Microphone: USB microphone");
    assert_eq!(m.0.borrow().info.mic, "usbmic");
    act(&mut h, "Play a test chime");
    assert_eq!(m.0.borrow().tests, 1);
}

#[test]
fn sound_each_card_has_its_own_volume_and_mute_that_are_saved_and_audited() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    assert!(says(&mut h, "Sound cards") && says(&mut h, "HDA Intel PCH (Master)"), "the card is listed with its control");
    act(&mut h, "Increase HDA Intel PCH (Master)");
    assert_eq!(m.0.borrow().info.cards[0].percent, 65);
    act(&mut h, "Mute HDA Intel PCH");
    assert!(m.0.borrow().info.cards[0].muted);
    act(&mut h, "Mute HDA Intel PCH");
    assert!(!m.0.borrow().info.cards[0].muted, "the same switch unmutes");
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.sound.card_volume".to_string(), "card0 65".to_string()));
    assert_eq!(a[1], ("settings.sound.card_volume".to_string(), "card0 muted".to_string()));
    assert_eq!(a[2], ("settings.sound.card_volume".to_string(), "card0 unmuted".to_string()));
}

#[test]
fn sound_a_card_without_a_mixer_is_not_listed_and_a_person_who_is_not_an_administrator_changes_no_card() {
    let m = MemSound::new();
    m.0.borrow_mut().info.cards.clear();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    assert!(!says(&mut h, "Sound cards"), "no card has a mixer, so there is no section");
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Increase HDA Intel PCH (Master)");
    assert!(says(&mut h, "Only administrators can change the volume of a sound card."));
    act(&mut h, "Volume control: HDA Intel PCH: Hardware");
    assert!(says(&mut h, "Only administrators can change the volume control."));
    act(&mut h, "Does the hardware volume work? HDA Intel PCH");
    assert!(says(&mut h, "Only administrators can change the volume control."));
    let s = m.0.borrow();
    assert_eq!((s.info.cards[0].percent, s.info.controls[0].mode), (60, 0));
    assert!(s.checks.is_empty() && s.base.audits.is_empty());
}

#[test]
fn sound_the_volume_control_of_a_card_is_chosen_from_automatic_hardware_and_software() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    assert!(says(&mut h, "Now using the card's hardware control."));
    act(&mut h, "Volume control: HDA Intel PCH: Software");
    assert_eq!(m.0.borrow().info.controls[0].mode, 2);
    act(&mut h, "Volume control: HDA Intel PCH: Hardware");
    assert_eq!(m.0.borrow().info.controls[0].mode, 1);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sound.volume_control".to_string(), "card0 Hardware".to_string()));
}

#[test]
fn sound_the_hardware_check_plays_two_tones_then_asks_which_was_quieter_and_the_answer_sets_the_control() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    act(&mut h, "Does the hardware volume work? HDA Intel PCH");
    assert_eq!(m.0.borrow().checks, vec!["card0".to_string()]);
    assert_eq!(audits(&m.0)[0], ("settings.sound.hwcheck".to_string(), "card0".to_string()));
    h.event(&UiEvent::Tick);
    assert!(says(&mut h, "Did the second tone sound"), "the question comes when the tones were played");
    act(&mut h, "No: it does nothing, use IYAKKI's own volume");
    assert_eq!(m.0.borrow().info.controls[0].mode, 2, "No means IYAKKI's own volume");
    assert!(says(&mut h, "IYAKKI's software volume is used."));
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sound.volume_control".to_string(), "card0 Software".to_string()));
    // again, and the answer is yes
    act(&mut h, "Does the hardware volume work? HDA Intel PCH");
    h.event(&UiEvent::Tick);
    act(&mut h, "Yes: the card's hardware volume works");
    assert_eq!(m.0.borrow().info.controls[0].mode, 1);
    // again, and the person leaves it as it is
    act(&mut h, "Does the hardware volume work? HDA Intel PCH");
    h.event(&UiEvent::Tick);
    act(&mut h, "Leave the setting as it is");
    assert_eq!(m.0.borrow().info.controls[0].mode, 1);
}

#[test]
fn sound_a_hardware_check_that_cannot_play_says_why_and_asks_nothing() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    m.0.borrow_mut().base.fail = Some("The sound server is not running.".into());
    act(&mut h, "Does the hardware volume work? HDA Intel PCH");
    assert!(says(&mut h, "The sound server is not running."));
    h.event(&UiEvent::Tick);
    assert!(!says(&mut h, "Did the second tone"), "nothing was played, so nothing is asked");
    m.0.borrow_mut().check_done = Some(("card0".into(), Err("The speaker is busy.".into())));
    h.event(&UiEvent::Tick);
    assert!(says(&mut h, "The speaker is busy.") && !says(&mut h, "Did the second tone"));
}

#[test]
fn sound_a_test_that_runs_makes_the_other_tests_wait_and_a_failure_is_said() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    act(&mut h, "Play a test chime");
    assert!(says(&mut h, "Busy: playing a test sound."));
    act(&mut h, "Play a test chime");
    act(&mut h, "Stereo test");
    assert_eq!(m.0.borrow().tests, 1, "the test buttons wait while one runs");
    assert!(m.0.borrow().patterns.is_empty());
    m.0.borrow_mut().info.busy = None;
    h.event(&UiEvent::Tick);
    assert!(!says(&mut h, "Busy:"), "the page reads the port at the beat while a test runs");
    m.0.borrow_mut().base.fail = Some("The sound server is not running.".into());
    act(&mut h, "Channel walk");
    assert!(says(&mut h, "The sound server is not running."));
    act(&mut h, "Channel walk");
    assert_eq!(m.0.borrow().patterns, vec![true]);
    assert_eq!(audits(&m.0).iter().map(|a| a.1.clone()).collect::<Vec<_>>(), vec!["default", "channel walk"]);
}

#[test]
fn sound_the_microphone_test_needs_a_microphone() {
    let m = MemSound::new();
    m.0.borrow_mut().info.mics.clear();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    act(&mut h, "Test the microphone");
    assert!(says(&mut h, "No microphone found"));
    assert_eq!(m.0.borrow().mic_tests, 0);
}

#[test]
fn sound_the_advanced_rows_save_the_mixer_the_browser_route_the_offset_and_the_boost() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    act(&mut h, "Sound mixer");
    act(&mut h, "Browser sound through the mixer (experimental)");
    act(&mut h, "Decrease Highlight timing offset");
    act(&mut h, "Increase Boost: HDA Intel");
    let s = m.0.borrow();
    assert!(s.info.mixer && s.info.web_mix);
    assert_eq!(s.info.highlight_offset_ms, -25);
    assert_eq!(s.info.boost[0].db, 1);
    let a: Vec<(String, String)> = s.base.audits.clone();
    assert_eq!(a[2], ("settings.sound.highlight_offset".to_string(), "-25".to_string()));
    assert_eq!(a[3], ("settings.sound.boost".to_string(), "card0 1".to_string()));
}

#[test]
fn sound_all_sound_goes_to_bluetooth_headphones_through_a_form_and_stops_again() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    act(&mut h, "Send sound to Bluetooth");
    assert!(says(&mut h, "Send the computer's sound to"));
    key(&mut h, UiKey::Enter);
    assert!(m.0.borrow().info.bluetooth.active);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sound.bluetooth".to_string(), "start".to_string()));
    assert!(says(&mut h, "All sound now goes to Headphones."));
    act(&mut h, "Stop sending sound to Bluetooth");
    assert!(!m.0.borrow().info.bluetooth.active);
    // with nothing paired the button waits
    m.0.borrow_mut().info.bluetooth.sinks.clear();
    key(&mut h, UiKey::Down);
    act(&mut h, "Send sound to Bluetooth");
    assert!(!says(&mut h, "Send the computer's sound to"));
}

#[test]
fn sound_the_built_in_t2_microphone_asks_first_and_only_where_the_chip_is() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    assert!(!has_control(&h.record(), "Allow the built-in microphone"), "no T2 chip, no button");
    m.0.borrow_mut().info.t2_mic = Some(false);
    key(&mut h, UiKey::Down);
    act(&mut h, "Allow the built-in microphone");
    assert!(says(&mut h, "Allow the Mac's built-in microphone"));
    key(&mut h, UiKey::Esc);
    assert_eq!(m.0.borrow().info.t2_mic, Some(false), "Esc turned the question down");
    act(&mut h, "Allow the built-in microphone");
    act(&mut h, "Allow");
    assert_eq!(m.0.borrow().info.t2_mic, Some(true));
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sound.t2mic".to_string(), "on".to_string()));
    act(&mut h, "Hide the built-in microphone");
    assert_eq!(m.0.borrow().info.t2_mic, Some(false));
    // an administrator who lost the role between the question and the yes is turned away
    act(&mut h, "Allow the built-in microphone");
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Allow");
    assert_eq!(m.0.borrow().info.t2_mic, Some(false));
}

// ---- System sounds ----

#[test]
fn system_sounds_the_master_switch_the_level_and_each_cue_are_saved_and_audited() {
    let m = MemSystemSounds::new();
    let mut h = host(Box::new(SystemSoundsPanel::new(Box::new(m.clone()))), 1280, 2000);
    act(&mut h, "System sounds");
    assert!(!m.0.borrow().sounds.enabled);
    act(&mut h, "Increase Level");
    assert_eq!(m.0.borrow().sounds.offset_db, -11);
    act(&mut h, "Sign out");
    assert!(!m.0.borrow().sounds.cues[1].on);
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.sysnd".to_string(), "all off".to_string()));
    assert_eq!(a[1], ("settings.sysnd.level".to_string(), "-11".to_string()));
    assert_eq!(a[2], ("settings.sysnd".to_string(), "logout off".to_string()));
    assert!(says(&mut h, "Sign out sound: off."));
}

#[test]
fn system_sounds_anyone_may_preview_only_an_administrator_changes_and_muted_sound_is_said() {
    let m = MemSystemSounds::new();
    m.0.borrow_mut().muted = true;
    let mut h = host(Box::new(SystemSoundsPanel::new(Box::new(m.clone()))), 1280, 2000);
    assert!(says(&mut h, "Sound is muted in Settings, Sound"));
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Sign in");
    assert!(says(&mut h, "Only administrators change the system sounds."));
    assert!(m.0.borrow().sounds.cues[0].on);
    act(&mut h, "Preview Sign in");
    assert_eq!(m.0.borrow().previewed, vec!["login"]);
    assert_eq!(audits(&m.0), vec![("settings.sysnd.preview".to_string(), "login".to_string())]);
}

#[test]
fn system_sounds_a_failed_save_is_said_and_the_switch_goes_back() {
    let m = MemSystemSounds::new();
    let mut h = host(Box::new(SystemSoundsPanel::new(Box::new(m.clone()))), 1280, 2000);
    m.0.borrow_mut().base.fail = Some("The settings file is busy.".into());
    act(&mut h, "New notification");
    assert!(says(&mut h, "The settings file is busy."));
    assert!(m.0.borrow().sounds.cues[2].on);
    assert!(audits(&m.0).is_empty());
}

// ---- Keyboard ----

#[test]
fn keyboard_choices_switches_and_sliders_are_saved_applied_and_audited() {
    let m = MemKeyboard::new();
    let mut h = host(Box::new(KeyboardPanel::new(Box::new(m.clone()))), 1280, 6000);
    act(&mut h, "Input profile: PC");
    assert_eq!(m.0.borrow().values["profile"], 2);
    act(&mut h, "Tap to click");
    assert_eq!(m.0.borrow().values["tap"], 0);
    act(&mut h, "Increase Mouse speed");
    assert_eq!(m.0.borrow().values["mouse_speed"], 105);
    act(&mut h, "Home swipe fingers: 3 fingers");
    assert_eq!(m.0.borrow().values["swipe_fingers"], 3);
    act(&mut h, "Delay: 300 ms");
    assert_eq!(m.0.borrow().values["repeat_delay"], 2);
    act(&mut h, "Function keys: Media keys first (Fn + F-key gives F1 to F12)");
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.keyboard".to_string(), "Input profile=PC".to_string()));
    assert_eq!(a[1], ("settings.keyboard".to_string(), "Tap to click=off".to_string()));
    assert_eq!(a[2], ("settings.keyboard".to_string(), "Mouse speed=105".to_string()));
    assert_eq!(a[3].1, "Home swipe fingers=3 fingers");
    assert_eq!(a[4].1, "Delay=300 ms");
}

#[test]
fn keyboard_only_an_administrator_changes_it_and_an_error_is_said() {
    let m = MemKeyboard::new();
    let mut h = host(Box::new(KeyboardPanel::new(Box::new(m.clone()))), 1280, 6000);
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Natural scrolling (trackpad)");
    assert!(says(&mut h, "Only administrators change the keyboard settings."));
    assert_eq!(m.0.borrow().values["natural"], 1);
    act(&mut h, "Probe the touch screen");
    assert!(m.0.borrow().jobs.is_empty());
    m.0.borrow_mut().base.admin = true;
    h.event(&UiEvent::Resized);
    m.0.borrow_mut().base.fail = Some("Saved, but not applied now: the input thread is not running.".into());
    act(&mut h, "Smooth scrolling");
    assert!(says(&mut h, "Saved, but not applied now"));
    assert_eq!(audits(&m.0).last().unwrap().1, "Smooth scrolling=on", "a choice that was saved but not applied is logged");
}

#[test]
fn keyboard_the_pointer_reset_and_the_touch_jobs_are_audited_and_the_machine_lines_are_shown() {
    let m = MemKeyboard::new();
    let mut h = host(Box::new(KeyboardPanel::new(Box::new(m.clone()))), 1280, 6000);
    assert!(says(&mut h, "Input profile: Automatic: PC"));
    assert!(says(&mut h, "Apple keyboard driver: not loaded"));
    assert!(says(&mut h, "224 Mute: Mute IYAKKI's sound"));
    act(&mut h, "Increase Mouse speed");
    act(&mut h, "Reset pointer to the profile's defaults");
    assert_eq!(m.0.borrow().values["mouse_speed"], 100);
    act(&mut h, "Probe the touch screen");
    act(&mut h, "Reset the touch screen");
    act(&mut h, "Play a test sound");
    assert_eq!(m.0.borrow().jobs, vec!["probe", "touchreset", "sound"]);
    let a: Vec<String> = audits(&m.0).into_iter().map(|x| x.0).collect();
    assert!(a.contains(&"settings.touch.probe".to_string()) && a.contains(&"settings.touch.reset".to_string()) && a.contains(&"settings.sound.test".to_string()));
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
