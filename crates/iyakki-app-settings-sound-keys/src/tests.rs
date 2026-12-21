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

/// Tap the control with this name. A choice is a row that opens its options (`Label`), so `Label: Option` opens the row first when its options are not showing.
fn act(h: &mut Host<PanelApp>, name: &str) {
    let mut l = h.record();
    if !has_control(&l, name) {
        let cuts: Vec<usize> = name.match_indices(": ").map(|(i, _)| i).collect();
        for i in cuts {
            let label = &name[..i];
            let open = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == label && x.action != 0).then_some(x.action) } else { None });
            if let Some(a) = open {
                h.event(&UiEvent::Action(a));
                l = h.record();
                break;
            }
        }
    }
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
fn sound_the_volume_row_says_in_one_short_line_whether_it_is_applied_by_the_card_or_in_software() {
    // the help line may wrap, so the drawn lines are read as one text
    let all = |h: &mut Host<PanelApp>| h.record().texts().iter().map(|t| t.to_string()).collect::<Vec<_>>().join(" ");
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    let t = all(&mut h);
    assert!(t.contains("also for web pages in the Browser: applied by the card"), "the plain card: {t}");
    assert!(!t.contains("in software"));
    m.0.borrow_mut().info.controls[0].using = "IYAKKI's software volume".into();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    let t = all(&mut h);
    assert!(t.contains("also for web pages in the Browser: applied in software"), "the software volume: {t}");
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
fn sound_the_player_line_switches_between_the_built_in_player_and_aplay_and_is_audited() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    assert!(!m.0.borrow().info.player_builtin, "aplay (old) until chosen");
    act(&mut h, "Player: built-in (new) / aplay (old)");
    assert!(m.0.borrow().info.player_builtin);
    assert!(says(&mut h, "Player: built-in (new)."));
    assert_eq!(m.0.borrow().base.audits.last().cloned(), Some(("settings.sound.player_engine".to_string(), "built-in".to_string())));
    act(&mut h, "Player: built-in (new) / aplay (old)");
    assert!(!m.0.borrow().info.player_builtin);
    assert_eq!(m.0.borrow().base.audits.last().cloned(), Some(("settings.sound.player_engine".to_string(), "aplay".to_string())));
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
    act(&mut h, "Two and three fingers swipe on a touch screen");
    assert_eq!(m.0.borrow().values["touch_swipe"], 0, "on to start with, the click turns it off");
    act(&mut h, "Delay: 300 ms");
    assert_eq!(m.0.borrow().values["repeat_delay"], 2);
    act(&mut h, "Function keys: Media keys first (Fn + F-key gives F1 to F12)");
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.keyboard".to_string(), "Input profile=PC".to_string()));
    assert_eq!(a[1], ("settings.keyboard".to_string(), "Tap to click=off".to_string()));
    assert_eq!(a[2], ("settings.keyboard".to_string(), "Mouse speed=105".to_string()));
    assert_eq!(a[3].1, "Home swipe fingers=3 fingers");
    assert_eq!(a[4].1, "Two and three fingers swipe on a touch screen=off");
    assert_eq!(a[5].1, "Delay=300 ms");
}

// F-SDK-2462: the on-screen keyboard button is a choice (Automatic, Always, Never); written before the row existed.
#[test]
fn keyboard_the_on_screen_keyboard_button_is_a_choice_saved_and_audited() {
    let m = MemKeyboard::new();
    let mut h = host(Box::new(KeyboardPanel::new(Box::new(m.clone()))), 1280, 6000);
    assert!(says(&mut h, "Show the on-screen keyboard button"), "the row is on the page");
    act(&mut h, "Show the on-screen keyboard button: Never");
    assert_eq!(m.0.borrow().values["osk_button"], 2);
    act(&mut h, "Show the on-screen keyboard button: Always");
    assert_eq!(m.0.borrow().values["osk_button"], 1);
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.keyboard".to_string(), "Show the on-screen keyboard button=Never".to_string()));
    assert_eq!(a[1].1, "Show the on-screen keyboard button=Always");
    assert!(KEYS.contains(&"osk_button"), "the shell adapter's list of known keys has it");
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

// ---- F-SDK-4300: the Keyboard page's scroll-test area (a list with its own scroll area inside the scrolling page)

/// The top edge of the control or text named exactly `name` in this frame (None: not on the screen).
fn top_of(l: &DisplayList, name: &str) -> Option<f32> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some(r.y) } else { None })
}

/// The rectangle of the control or text named exactly `name` in this frame.
fn rect_of(l: &DisplayList, name: &str) -> Option<iyakki_ui_sdk::geom::Rect> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some(*r) } else { None })
}

/// The first numbered row of the scroll test that is on the screen (its number).
fn first_test_row(l: &DisplayList) -> Option<usize> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { h.name.strip_prefix("Scroll test row ").and_then(|n| n.parse().ok()) } else { None })
}

const TEST_TITLE: &str = "Scroll test: roll the wheel or use two fingers here";

fn hover(h: &mut Host<PanelApp>, x: f32, y: f32) {
    h.pointer(iyakki_ui_sdk::event::Pointer { id: 0, x, y, phase: iyakki_ui_sdk::event::Phase::Move, t_ms: 0 });
}

/// The keyboard page in a pane short enough that the page itself scrolls, wheeled down (pointer at the left edge, off the list) until
/// the whole scroll-test list is on the screen. Returns the host and the list's first row rectangle.
fn keyboard_with_test_list_in_view() -> (Host<PanelApp>, iyakki_ui_sdk::geom::Rect) {
    let mut h = host(Box::new(KeyboardPanel::new(Box::new(MemKeyboard::new()))), 1280, 720);
    hover(&mut h, 2.0, 2.0);
    for _ in 0..400 {
        let l = h.record();
        if let (Some(t), Some(r)) = (rect_of(&l, TEST_TITLE), rect_of(&l, "Scroll test row 1")) {
            if t.y >= 0.0 && r.y + 6.0 * r.h <= 720.0 {
                return (h, r);
            }
        }
        h.event(&UiEvent::Wheel(-1));
    }
    panic!("the scroll test never came into view");
}

/// F-SDK-4300: the Keyboard page has a scroll-test area under the scrolling rows: a titled list of numbered rows, taller than its window,
/// with a scroll bar of its own.
#[test]
fn keyboard_has_a_scroll_test_list_of_numbered_rows_taller_than_its_window() {
    let (mut h, _) = keyboard_with_test_list_in_view();
    let l = h.record();
    assert!(has_control(&l, TEST_TITLE));
    assert_eq!(first_test_row(&l), Some(1));
    assert!(!has_control(&l, "Scroll test row 60"), "60 rows are more than the window shows");
    let bars = l.ops.iter().filter(|o| matches!(o, Op::Hit(_, x) if x.name == "Scroll bar")).count();
    assert_eq!(bars, 2, "the page's bar and the list's own bar");
    // it sits after the scrolling rows (the Mouse wheel click choice, the last of them, is above it when it is on the screen)
    let wheel_row = l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { x.name.starts_with("Mouse wheel click").then_some(r.y) } else { None });
    if let Some(y) = wheel_row {
        assert!(y < top_of(&l, TEST_TITLE).unwrap(), "under the scrolling rows");
    }
}

/// F-SDK-4300, the nested-scroll rule of the page kit: a wheel over the list moves the list and not the page; a wheel elsewhere moves
/// the page; a wheel the list cannot use (it is at its top) goes on to the page; a drag that starts on the list moves the list.
#[test]
fn keyboard_scroll_test_takes_the_wheel_and_the_drag_over_it_and_the_page_takes_the_rest() {
    let (mut h, r1) = keyboard_with_test_list_in_view();
    let l = h.record();
    let t0 = top_of(&l, TEST_TITLE).unwrap();
    // the wheel over the list: the list moves, the page does not
    hover(&mut h, r1.x + 20.0, r1.y + r1.h / 2.0);
    h.event(&UiEvent::Wheel(-3));
    let l = h.record();
    assert_eq!(top_of(&l, TEST_TITLE), Some(t0), "the page stayed");
    assert!(first_test_row(&l).unwrap_or(0) > 1, "the list moved down its rows");
    // up the list to its top (the list uses that wheel), then one more notch: the list cannot use it, so it goes on to the page
    h.event(&UiEvent::Wheel(50));
    let l = h.record();
    assert_eq!(first_test_row(&l), Some(1), "the list is back at its top");
    assert_eq!(top_of(&l, TEST_TITLE), Some(t0), "the list used that wheel itself");
    h.event(&UiEvent::Wheel(1));
    let l = h.record();
    assert!(top_of(&l, TEST_TITLE).is_some_and(|y| y > t0), "what the list could not use moved the page up");
    // back in view, then a wheel off the list moves the page only
    let (mut h, r1) = keyboard_with_test_list_in_view();
    let t0 = top_of(&h.record(), TEST_TITLE).unwrap();
    hover(&mut h, 2.0, 2.0);
    h.event(&UiEvent::Wheel(-1));
    let l = h.record();
    assert!(top_of(&l, TEST_TITLE).unwrap() < t0, "the page moved");
    assert_eq!(first_test_row(&l), Some(1), "the list did not");
    // a drag that starts on the list moves the list, not the page
    let r1 = rect_of(&l, "Scroll test row 1").unwrap_or(r1);
    let t1 = top_of(&l, TEST_TITLE).unwrap();
    let (x, y) = (r1.x + 20.0, r1.y + r1.h / 2.0);
    use iyakki_ui_sdk::event::Gesture;
    h.event(&UiEvent::Gesture(Gesture::DragStart { x, y }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -3.0 * r1.h }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 0.0, dy: -3.0 * r1.h }));
    let l = h.record();
    assert_eq!(top_of(&l, TEST_TITLE), Some(t1), "the page stayed under the drag");
    assert!(first_test_row(&l).unwrap_or(0) > 1, "the list followed the finger");
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the system sounds page runs its own tools ----

#[test]
fn system_sounds_tools_say_the_state_and_set_the_switch_a_cue_and_the_level_as_the_rows_do() {
    let m = MemSystemSounds::new();
    let mut p = SystemSoundsPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("system_sounds_status", "{}").unwrap();
    assert!(said.contains("on") && said.contains("-12 dB") && said.contains("Sign in: on") && said.contains("Job finished: on"), "{said}");
    p.run_tool("system_sounds_set", r#"{"cue":"logout","enabled":false}"#).unwrap();
    assert!(!m.0.borrow().sounds.cues[1].on);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sysnd".to_string(), "logout off".to_string()), "the same audit line as the row");
    p.run_tool("system_sounds_set", r#"{"cue":"New notification","enabled":false}"#).unwrap();
    assert!(!m.0.borrow().sounds.cues[2].on, "a cue is named by its label as well as its id");
    p.run_tool("system_sounds_set", r#"{"offset_db":-20}"#).unwrap();
    assert_eq!(m.0.borrow().sounds.offset_db, -20);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sysnd.level".to_string(), "-20".to_string()));
    p.run_tool("system_sounds_set", r#"{"enabled":false}"#).unwrap();
    assert!(!m.0.borrow().sounds.enabled);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sysnd".to_string(), "all off".to_string()));
    assert!(p.run_tool("system_sounds_set", r#"{"offset_db":-50}"#).is_err(), "a level outside the page's range is refused, not clamped");
    assert_eq!(m.0.borrow().sounds.offset_db, -20);
    assert!(p.run_tool("system_sounds_set", r#"{"cue":"nope","enabled":true}"#).unwrap_err().contains("Sign in"), "the refusal names the cues there are");
    assert!(p.run_tool("system_sounds_set", r#"{"cue":"login"}"#).is_err(), "a cue needs enabled");
    assert!(p.run_tool("system_sounds_set", "{}").is_err());
    let n = audits(&m.0).len();
    p.run_tool("system_sounds_set", r#"{"enabled":false}"#).unwrap();
    assert_eq!(audits(&m.0).len(), n, "the state it already has changes and audits nothing");
    m.0.borrow_mut().base.admin = false;
    assert!(p.run_tool("system_sounds_set", r#"{"enabled":true}"#).unwrap_err().contains("administrators"));
    assert!(!m.0.borrow().sounds.enabled);
}

#[test]
fn sound_tools_say_where_sound_plays_the_cards_and_bluetooth_and_choose_an_output_or_a_card_volume_as_the_rows_do() {
    let m = MemSound::new();
    let mut p = SoundPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("sound_output_status", "{}").unwrap();
    assert!(said.contains("Sound plays on HDMI: PDM-15T (Automatic).") && said.contains("hdmi0") && said.contains("usb1"), "{said}");
    let said = p.run_tool("sound_card_status", "{}").unwrap();
    assert!(said.contains("HDA Intel PCH") && said.contains("60%"), "{said}");
    let said = p.run_tool("bluetooth_audio_status", "{}").unwrap();
    assert!(said.contains("not going to a Bluetooth device") && said.contains("Headphones"), "{said}");
    p.run_tool("sound_output_set", r#"{"key":"usb1"}"#).unwrap();
    assert_eq!(m.0.borrow().info.output, "usb1");
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sound.output".to_string(), "usb1".to_string()), "the page's own audit line");
    p.run_tool("sound_output_set", r#"{"key":""}"#).unwrap();
    assert_eq!(m.0.borrow().info.output, "", "an empty key is Automatic");
    assert_eq!(audits(&m.0).last().unwrap().1, "automatic");
    assert!(p.run_tool("sound_output_set", r#"{"key":"nope"}"#).unwrap_err().contains("hdmi0"), "the refusal names the outputs there are");
    p.run_tool("sound_card_volume_set", r#"{"card":0,"percent":30}"#).unwrap();
    assert_eq!(m.0.borrow().info.cards[0].percent, 30);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.sound.card_volume".to_string(), "card0 30".to_string()));
    p.run_tool("sound_card_volume_set", r#"{"card":0,"muted":true}"#).unwrap();
    assert!(m.0.borrow().info.cards[0].muted);
    assert_eq!(audits(&m.0).last().unwrap().1, "card0 muted");
    let n = audits(&m.0).len();
    p.run_tool("sound_card_volume_set", r#"{"card":0,"muted":true}"#).unwrap();
    assert_eq!(audits(&m.0).len(), n, "muted already: nothing changes or is audited");
    assert!(p.run_tool("sound_card_volume_set", r#"{"card":0,"percent":140}"#).is_err());
    assert!(p.run_tool("sound_card_volume_set", r#"{"card":9,"percent":10}"#).is_err(), "a card the page does not list");
    assert!(p.run_tool("sound_card_volume_set", r#"{"card":0}"#).is_err());
    // the volume control of a card goes through the hardware check on the page, a Bluetooth route asks which device: the core's own tools do those
    for t in ["sound_volume_control_set"] {
        assert!(p.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
    m.0.borrow_mut().base.admin = false;
    assert!(p.run_tool("sound_output_set", r#"{"key":"hdmi0"}"#).unwrap_err().contains("administrators"));
    assert_eq!(m.0.borrow().info.output, "");
}

#[test]
fn keyboard_tools_say_what_the_machine_says_and_set_the_pointer_speeds_in_percent_as_the_sliders_do() {
    let m = MemKeyboard::new();
    let mut p = KeyboardPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("keyboard_status", "{}").unwrap();
    assert!(said.contains("Input profile: Automatic: PC") && said.contains("Apple keyboard driver: not loaded"), "{said}");
    let said = p.run_tool("pointer_speed_status", "{}").unwrap();
    assert!(said.contains("Mouse speed: 100%") && said.contains("Touchpad speed: 100%"), "{said}");
    p.run_tool("pointer_speed_set", r#"{"mouse":200,"touchpad":150}"#).unwrap();
    assert_eq!((m.0.borrow().values["mouse_speed"], m.0.borrow().values["pad_speed"]), (200, 150));
    assert!(audits(&m.0).iter().any(|(a, d)| a == "settings.keyboard" && d.contains("200")) && audits(&m.0).iter().any(|(a, d)| a == "settings.keyboard" && d.contains("150")));
    assert!(p.run_tool("pointer_speed_set", r#"{"mouse":10}"#).is_err() && p.run_tool("pointer_speed_set", r#"{"touchpad":400}"#).is_err(), "outside 25 to 300 is refused, not clamped");
    assert_eq!(m.0.borrow().values["mouse_speed"], 200);
    assert!(p.run_tool("pointer_speed_set", "{}").is_err());
    let n = audits(&m.0).len();
    p.run_tool("pointer_speed_set", r#"{"mouse":200}"#).unwrap();
    assert_eq!(audits(&m.0).len(), n, "the speed it already has changes and audits nothing");
    // every other keyboard setting is a choice with words of its own on the page: the core's own tool of the same name sets it
    assert!(p.run_tool("keyboard_set", r#"{"setting":"tap","value":"on"}"#).unwrap_err().contains("core"));
    m.0.borrow_mut().base.admin = false;
    assert!(p.run_tool("pointer_speed_set", r#"{"mouse":100}"#).unwrap_err().contains("administrators"));
}

#[test]
fn sound_a_volume_changed_from_outside_the_page_shows_on_the_open_page_within_a_few_beats_and_a_quiet_page_is_not_rebuilt() {
    // KI-3961: `dev config set sound.volume 30` went to the core; the open page kept showing the old value and its next click overwrote the 30
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    assert!(says(&mut h, "50 %"));
    m.0.borrow_mut().info.volume_pct = 30;
    for _ in 0..40 {
        h.event(&UiEvent::Tick);
    }
    assert!(says(&mut h, "30 %"), "the page still shows the old volume");
    assert!(!says(&mut h, "50 %"));
    // muted from outside shows too
    m.0.borrow_mut().info.muted = true;
    for _ in 0..40 {
        h.event(&UiEvent::Tick);
    }
    assert!(says(&mut h, "IYAKKI sound is muted."));
    // and the next click starts from the new value, not the old one
    m.0.borrow_mut().info.muted = false;
    for _ in 0..40 {
        h.event(&UiEvent::Tick);
    }
    act(&mut h, "Increase IYAKKI volume");
    assert_eq!(m.0.borrow().info.volume_pct, 35);
}

// ---- groups of rows (owner request 2026-12-06, the Ubuntu-style page): a bold heading, one rounded group, one control at the right of each row -----------

#[test]
fn a_choice_is_one_row_with_its_value_and_opens_its_options_and_a_pick_closes_them() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    let l = h.record();
    assert!(has_control(&l, "Sound output") && !has_control(&l, "Sound output: USB: Headset \u{b7} ready"), "closed: one row, no radio buttons");
    act(&mut h, "Sound output");
    let l = h.record();
    assert!(has_control(&l, "Sound output: USB: Headset \u{b7} ready") && has_control(&l, "Sound output: Automatic (follows what is connected)"), "open: the options");
    act(&mut h, "Sound output: USB: Headset \u{b7} ready");
    assert_eq!(m.0.borrow().info.output, "usb1");
    assert!(!has_control(&h.record(), "Sound output: Automatic (follows what is connected)"), "a pick closes the list");
}

#[test]
fn a_number_row_shows_its_number_and_a_row_says_one_quiet_line_not_a_paragraph() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m))), 1280, 3000);
    let l = h.record();
    assert!(says(&mut h, "50 %"), "the volume number is shown");
    for t in l.texts() {
        assert!(t.chars().count() < 160, "a line is too long: {t}");
    }
    assert!(has_control(&l, "Decrease IYAKKI volume") && has_control(&l, "Increase IYAKKI volume"));
}

#[test]
fn the_keyboard_walks_the_rows_and_changes_them() {
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    h.record();
    key(&mut h, UiKey::Down); // the second row: IYAKKI volume
    h.record();
    key(&mut h, UiKey::Right);
    assert_eq!(m.0.borrow().info.volume_pct, 55, "Right takes one step of the slider");
    h.record();
    key(&mut h, UiKey::Left);
    assert_eq!(m.0.borrow().info.volume_pct, 50);
    key(&mut h, UiKey::Down); // Mute
    h.record();
    key(&mut h, UiKey::Enter);
    assert!(m.0.borrow().info.muted, "Enter flips the switch the keyboard is on");
}

#[test]
fn every_page_does_not_overlap_or_leave_the_screen_at_three_sizes_and_text_1x_and_3x() {
    for (w, hh) in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            for p in panels() {
                let id = p.id();
                let mut h = host(p, w, hh);
                h.text_scale = scale;
                h.resize(w as f32, hh as f32);
                let l = h.record();
                iyakki_settings_panel::cardcheck::assert_laid_out(&l, (w, hh), id, 100);
            }
        }
    }
}

// ---- the slider (F-SET-31): the value shown, a draggable track, arrows and minus and plus ------------------------------------------------------------

#[test]
fn dragging_the_volume_track_sets_the_volume_in_steps_and_audits_it_and_the_page_does_not_scroll_with_that_finger() {
    use iyakki_ui_sdk::event::{Phase, Pointer};
    let m = MemSound::new();
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    let l = h.record();
    let (r, track) = l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { (x.role == Role::Slider && x.name == "IYAKKI volume").then(|| (*r, x.clone())) } else { None }).expect("the volume has a track");
    assert!(track.value.contains("50"), "the value is on the track's words: {track:?}");
    let at = |f: f32, phase| Pointer { id: 0, x: r.x + r.w * f, y: r.y + r.h / 2.0, phase, t_ms: 0 };
    h.pointer(at(0.8, Phase::Down));
    assert_eq!(m.0.borrow().info.volume_pct, 80, "a press sets the value under the finger, snapped to the step");
    h.record();
    h.pointer(at(0.2, Phase::Move));
    assert_eq!(m.0.borrow().info.volume_pct, 20, "the drag carries on");
    h.pointer(at(0.2, Phase::Up));
    h.record();
    h.pointer(at(0.9, Phase::Move));
    assert_eq!(m.0.borrow().info.volume_pct, 20, "after the lift a move changes nothing");
    assert!(audits(&m.0).iter().any(|(a, d)| a == "settings.sound.volume" && d == "80") && audits(&m.0).iter().any(|(a, d)| a == "settings.sound.volume" && d == "20"));
    act(&mut h, "Increase IYAKKI volume");
    assert_eq!(m.0.borrow().info.volume_pct, 25, "minus and plus still work");
}

// ---- F-SDK-9976c: a core that did not answer is not "no sound output" and "no Bluetooth speaker paired" -----------------------------------------

#[test]
fn sound_a_core_that_did_not_serve_the_sound_is_said_with_a_retry_and_never_shown_as_no_output_or_no_bluetooth() {
    let m = MemSound::new();
    {
        let mut s = m.0.borrow_mut();
        s.unserved = true;
        s.info.outputs.clear();
        s.info.bluetooth.sinks.clear();
    }
    let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), 1280, 3000);
    assert!(says(&mut h, "The core did not answer"), "the page says the core did not answer");
    assert!(!says(&mut h, "No sound output was found."), "an unserved core is not a computer with no output");
    assert!(has_control(&h.record(), "Retry"), "a Retry is on the page");
    act(&mut h, "Send sound to Bluetooth");
    assert!(says(&mut h, "The core did not answer"), "the Bluetooth button says it too");
    assert!(!says(&mut h, "No headphones or speaker are paired"), "an unserved core is not 'none paired'");
    // the chat tools say it too
    let mut p = SoundPanel::new(Box::new(m.clone()));
    assert!(p.run_tool("sound_output_status", "{}").unwrap().contains("did not answer"));
    assert!(p.run_tool("bluetooth_audio_status", "{}").unwrap().contains("did not answer"));
    // once the core answers, Retry reads again and the page is as before
    m.0.borrow_mut().unserved = false;
    act(&mut h, "Retry");
    assert!(!has_control(&h.record(), "Retry"), "Retry goes away once the core answers");
    assert!(says(&mut h, "No sound output was found."), "served and empty keeps the old words");
}

#[test]
fn sound_the_unserved_page_fits_at_three_sizes_and_text_3x() {
    let m = MemSound::new();
    m.0.borrow_mut().unserved = true;
    for (w, hh, scale) in [(1280u32, 720u32, 1.0f32), (800, 480, 1.0), (360, 740, 1.0), (1280, 720, 3.0), (800, 480, 3.0), (360, 740, 3.0)] {
        let mut h = host(Box::new(SoundPanel::new(Box::new(m.clone()))), w, hh);
        h.text_scale = scale;
        let l = h.record();
        assert!(l.texts().join(" ").contains("answer"), "{w}x{hh} at text {scale}: the page says the core did not answer ({:?})", l.texts());
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                if hit.role != Role::Text {
                    assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5, "{w}x{hh}: {} runs out of the pane", hit.name);
                }
            }
        }
    }
}
