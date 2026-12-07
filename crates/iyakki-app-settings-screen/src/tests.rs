//! The tests of the `screen` area: the area rules (wave 0), then each panel over its in-memory fake: a change saves and is audited, a refusal is
//! shown and the row goes back, a person who is not an administrator is turned away, an error or a busy port is shown, and every page draws inside
//! the pane at five sizes with every control named.

use std::collections::HashSet;

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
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
    // a heading and its row can share a name: the control is the one that does something
    let pick = |want: bool| l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name && (h.action != 0) == want).then_some(h.action) } else { None });
    pick(true).or_else(|| pick(false)).unwrap_or_else(|| panic!("no control named {name}"))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

/// Press the control with this name (its action, as the host would send it for a tap).
fn act<A: UiApp>(h: &mut Host<A>, name: &str) {
    let l = h.record();
    // a page with many buttons keeps the rest behind "More"; a choice shows its options only while it is open: a person opens it first, as the test does
    let a = if has_control(&l, name) {
        action_of(&l, name)
    } else if let Some((row, _)) = name.rsplit_once(": ").filter(|(row, _)| has_control(&l, row)) {
        let open = action_of(&l, row);
        if open == 0 {
            // a row that cannot be changed opens nothing: nothing to press
            return;
        }
        h.event(&UiEvent::Action(open));
        action_of(&h.record(), name)
    } else if has_control(&l, "More") {
        let more = action_of(&l, "More");
        h.event(&UiEvent::Action(more));
        action_of(&h.record(), name)
    } else {
        action_of(&l, name)
    };
    h.event(&UiEvent::Action(a));
}

fn says(h: &mut Host<PanelApp>, part: &str) -> bool {
    h.record().texts().iter().any(|t| t.contains(part))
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
has_base!(DisplayState, DisplaysMem, SaverMem, AccessMem);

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
    assert_eq!(AREA, "screen");
}

#[test]
fn the_panels_answer_for_exactly_the_pages_of_the_area_with_their_keywords_and_gates() {
    let ps = panels();
    assert_eq!(ps.len(), PAGES.len());
    for (p, page) in ps.iter().zip(PAGES) {
        assert_eq!(p.id(), *page);
        assert_eq!(p.area(), AREA);
        assert_eq!(p.group(), GROUP);
        assert!(!p.title().is_empty() && !p.port().is_empty());
        assert_eq!(KEYWORDS.iter().find(|k| k.0 == *page).map(|k| k.1), Some(p.keywords()), "{page}: keywords are the old Tab::keywords");
        assert!(p.summary().is_some(), "{page}: a line for the Overview");
    }
    // the hardware pages are hidden in cloud mode, Accessibility is for everyone
    for page in ["display", "displays", "screensaver"] {
        let p = ps.iter().find(|p| p.id() == page).unwrap();
        assert_eq!(p.gate(), Gate::HARDWARE);
    }
    assert_eq!(ps[3].gate(), Gate::EVERYONE);
    assert!(ps[3].aliases().contains(&"screenreader") && ps[3].aliases().contains(&"access"));
}

#[test]
fn the_chat_tools_keep_their_names_and_the_ones_that_change_something_ask() {
    let ps = panels();
    let mut names = HashSet::new();
    for p in &ps {
        for t in p.tool_specs() {
            assert!(names.insert(t.name.clone()), "{} listed twice", t.name);
            let changes = t.name.ends_with("_set") || t.name.ends_with("_set_auto") || t.name.ends_with("_choose") || t.name.ends_with("_preview");
            assert_eq!(t.ask, changes, "{}: a tool that changes something asks, a read tool does not", t.name);
            assert!(t.schema.starts_with('{'));
        }
    }
    for n in ["display_themes", "display_theme_set", "displays_status", "displays_look_again", "displays_size_set", "monitor_brightness_set", "screensaver_set", "lock_screen_set_auto", "accessibility_set"] {
        assert!(names.contains(n), "{n}");
    }
}

#[test]
fn the_code_names_no_machine_access_and_no_colour_of_its_own() {
    for (name, code) in [("lib.rs", include_str!("lib.rs")), ("kit.rs", include_str!("kit.rs")), ("ports.rs", include_str!("ports.rs")), ("display.rs", include_str!("display.rs")), ("displays.rs", include_str!("displays.rs")), ("screensaver.rs", include_str!("screensaver.rs")), ("access.rs", include_str!("access.rs"))] {
        let code = code.split("#[cfg(test)]").next().unwrap();
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "\"/proc", "\"/sys", "\"/dev", ".unwrap()"] {
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
    }
}

// ---- drawing ----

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
                    if hit.role != iyakki_ui_sdk::canvas::Role::Text {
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
    let mut h = host(Box::new(AccessPanel::new(Box::new(MemAccess::new()))), 360, 400);
    let before = h.record();
    h.event(&UiEvent::Wheel(-6));
    let after = h.record();
    assert_ne!(before.to_text(), after.to_text(), "the wheel moved nothing");
}

// ---- Display ----

#[test]
fn display_a_size_and_a_theme_are_saved_and_audited_and_the_wallpaper_goes_through_the_context() {
    let m = MemDisplay::new();
    let mut h = host(Box::new(DisplayPanel::new(Box::new(m.clone()))), 1280, 1400);
    act(&mut h, "Text and button size: Large 125%");
    assert_eq!(m.0.borrow().level, 2);
    assert!(says(&mut h, "Text and buttons: Large 125%."));
    act(&mut h, "Theme: Light");
    assert_eq!(m.0.borrow().theme, 1);
    act(&mut h, "Wallpaper: Dusk");
    assert!(says(&mut h, "Wallpaper: Dusk."));
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.display.text_size".to_string(), "Large".to_string()));
    assert_eq!(a[1], ("settings.display.theme".to_string(), "Light".to_string()));
    assert_eq!(a[2].0, "settings.display.wallpaper");
}

#[test]
fn display_a_refusal_is_shown_and_the_row_goes_back_to_what_the_port_holds() {
    let m = MemDisplay::new();
    let mut h = host(Box::new(DisplayPanel::new(Box::new(m.clone()))), 1280, 1400);
    m.0.borrow_mut().base.fail = Some("The size could not be saved: disk full.".into());
    act(&mut h, "Text and button size: Huge 200%");
    assert!(says(&mut h, "disk full"));
    assert_eq!(m.0.borrow().level, 1, "nothing saved");
    assert!(audits(&m.0).is_empty(), "a change that did not go through is not audited");
    let l = h.record();
    assert!(l.ops.iter().any(|o| matches!(o, Op::Hit(_, x) if x.name == "Text and button size" && x.value == "Normal 100%")), "the row shows what the port holds");
}

#[test]
fn display_the_brightness_is_for_administrators_and_look_again_asks_the_port() {
    let m = MemDisplay::new();
    let mut h = host(Box::new(DisplayPanel::new(Box::new(m.clone()))), 1280, 1400);
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Increase Brightness");
    assert!(says(&mut h, "Only an administrator changes the brightness."));
    assert_eq!(m.0.borrow().brightness, Some(60));
    m.0.borrow_mut().base.admin = true;
    act(&mut h, "Increase Brightness");
    assert_eq!(m.0.borrow().brightness, Some(65));
    assert_eq!(audits(&m.0).last().unwrap().0, "settings.display");
    act(&mut h, "Look again");
    assert_eq!(m.0.borrow().looked, 1);
}

#[test]
fn display_without_a_backlight_has_no_brightness_row() {
    let m = MemDisplay::new();
    m.0.borrow_mut().brightness = None;
    let mut h = host(Box::new(DisplayPanel::new(Box::new(m))), 1280, 1400);
    assert!(!has_control(&h.record(), "Increase Brightness"));
}

// ---- Displays ----

#[test]
fn displays_a_size_and_a_place_are_a_draft_that_apply_tries_and_keep_or_go_back_settles() {
    let m = MemDisplays::new();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    assert!(!says(&mut h, "Changed here, not applied yet"));
    act(&mut h, "DP-1: size: 1280x720");
    act(&mut h, "DP-1: place: Below the main one");
    act(&mut h, "Mirror");
    assert!(says(&mut h, "Changed here, not applied yet"));
    act(&mut h, "Apply");
    {
        let s = m.0.borrow();
        let d = s.applied.last().expect("applied");
        assert_eq!(d.sizes.iter().find(|x| x.0 == "DP-1").unwrap().1, (1280, 720));
        assert_eq!(d.placements.iter().find(|x| x.0 == "DP-1").unwrap().1, 3);
        assert!(d.mirror);
        assert_eq!(s.st.trial_secs, Some(15));
    }
    assert!(says(&mut h, "undone in 15 s"));
    act(&mut h, "Go back");
    assert_eq!(m.0.borrow().st.trial_secs, None);
    act(&mut h, "Apply");
    act(&mut h, "Keep");
    assert_eq!(m.0.borrow().st.trial_secs, None);
    assert!(says(&mut h, "Display settings kept."));
}

#[test]
fn displays_a_person_who_is_not_an_administrator_is_turned_away() {
    let m = MemDisplays::new();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    act(&mut h, "DP-1: size: 1280x720");
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Apply");
    assert!(says(&mut h, "Only an administrator changes the displays."));
    assert!(m.0.borrow().applied.is_empty(), "nothing was applied");
    // the next frame shows the rows and the buttons that change something as unavailable
    let more = action_of(&h.record(), "More");
    h.event(&UiEvent::Action(more));
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name == "Identify"));
    act(&mut h, "Identify");
    assert_eq!(m.0.borrow().identified, 0);
    act(&mut h, "Look again");
    assert_eq!(m.0.borrow().looked, 1, "reading is for everyone");
}

#[test]
fn displays_a_busy_display_loop_is_said_and_nothing_goes_into_the_trial() {
    let m = MemDisplays::new();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    act(&mut h, "DP-1: size: 1280x720");
    m.0.borrow_mut().base.fail = Some("The display loop is busy.".into());
    act(&mut h, "Apply");
    assert!(says(&mut h, "The display loop is busy."));
    assert_eq!(m.0.borrow().st.trial_secs, None);
    assert!(audits(&m.0).is_empty());
}

#[test]
fn displays_one_framebuffer_display_keeps_a_size_for_the_next_start_unless_features_are_off() {
    let m = MemDisplays::framebuffer();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    assert!(says(&mut h, "One picture on every screen"));
    assert!(says(&mut h, "the card is held by another program"));
    assert!(!has_control(&h.record(), "Apply"), "no Apply without the shell driving the screen");
    act(&mut h, "HDMI-A-1: size: 1280x720");
    act(&mut h, "Keep this size for the next start");
    assert_eq!(m.0.borrow().st.saved_size, Some((1280, 720)));
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.resolution".to_string(), "HDMI-A-1 1280x720".to_string()));
    m.0.borrow_mut().st.saved_size = None;
    act(&mut h, "Use layouts and extra displays: Off");
    assert_eq!(m.0.borrow().st.features, 2);
    act(&mut h, "HDMI-A-1: size: 1920x1080");
    act(&mut h, "HDMI-A-1: size: 1280x720");
    act(&mut h, "Keep this size for the next start");
    assert!(says(&mut h, "Screen features are switched off"));
    assert_eq!(m.0.borrow().st.saved_size, None);
}

#[test]
fn displays_the_monitors_that_answer_over_ddc_are_looked_at_chosen_and_set() {
    let m = MemDisplays::new();
    m.0.borrow_mut().mons = vec![Monitor { id: "i2c-4".into(), label: "Dell U2720Q".into(), percent: Ok(50), chosen: false }];
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    assert!(!has_control(&h.record(), "Brighter"));
    act(&mut h, "Look at monitors");
    assert!(says(&mut h, "Dell U2720Q: 50%"));
    act(&mut h, "Choose monitor");
    assert!(says(&mut h, "(chosen)"));
    act(&mut h, "Brighter");
    assert_eq!(m.0.borrow().mons[0].percent, Ok(60));
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.monitor_brightness".to_string(), "60%".to_string()));
    act(&mut h, "Darker");
    act(&mut h, "Darker");
    assert_eq!(m.0.borrow().mons[0].percent, Ok(40));
}

#[test]
fn displays_a_touch_screen_is_shown_on_the_next_display_and_calibration_starts_and_stops() {
    let m = MemDisplays::new();
    m.0.borrow_mut().st.touch = vec![TouchLine { id: "t1".into(), name: "ILITEK".into(), display: Some("HDMI-A-1".into()), chosen: false }];
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    assert!(says(&mut h, "ILITEK -> HDMI-A-1 (matched automatically)"));
    act(&mut h, "Touch screen: change display");
    assert_eq!(m.0.borrow().st.touch[0].display.as_deref(), Some("HDMI-A-1"));
    assert!(m.0.borrow().st.touch[0].chosen);
    act(&mut h, "Touch screen: change display");
    assert_eq!(m.0.borrow().st.touch[0].display.as_deref(), Some("DP-1"));
    act(&mut h, "Touch calibration");
    assert!(m.0.borrow().st.calibrating.is_some());
    act(&mut h, "Stop calibration");
    assert!(m.0.borrow().st.calibrating.is_none());
}

#[test]
fn displays_the_arrangement_picture_names_each_display_and_a_trial_counts_down_by_itself() {
    let m = MemDisplays::new();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 800, 1400);
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name == "display 1 HDMI-A-1") && l.a11y().iter().any(|n| n.name == "display 2 DP-1"));
    m.0.borrow_mut().st.trial_secs = Some(9);
    h.event(&UiEvent::Tick);
    assert!(says(&mut h, "undone in 9 s"), "the page reads the display loop at the beat");
}

// ---- Screen saver ----

#[test]
fn screensaver_a_choice_is_saved_and_audited_and_a_choice_that_cannot_be_saved_is_said() {
    let m = MemScreensaver::new();
    let mut h = host(Box::new(ScreensaverPanel::new(Box::new(m.clone()))), 1280, 2400);
    act(&mut h, "Idle for: 30 min");
    assert_eq!(AFTER[m.0.borrow().person.after], 30);
    act(&mut h, "Screen saver style: Stars");
    assert_eq!(m.0.borrow().person.style, 4);
    act(&mut h, "Lock the screen when idle: 15 min");
    assert_eq!(AUTO_LOCK[m.0.borrow().auto_lock], 15);
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.screensaver".to_string(), "idle for: 30 min".to_string()));
    assert_eq!(a[1].1, "style: Stars");
    assert_eq!(a[2], ("settings.lockscreen".to_string(), "automatic lock: 15 min".to_string()));
    m.0.borrow_mut().base.fail = Some("The file is read-only.".into());
    act(&mut h, "Dim the screen first: 50%");
    assert!(says(&mut h, "The file is read-only."));
    assert_eq!(m.0.borrow().person.dim, 0);
    assert_eq!(audits(&m.0).len(), 3);
}

#[test]
fn screensaver_the_second_delay_only_counts_with_the_saver_and_only_administrators_see_the_sign_in_rows() {
    let m = MemScreensaver::new();
    let mut h = host(Box::new(ScreensaverPanel::new(Box::new(m.clone()))), 1280, 2400);
    act(&mut h, "When the screen is idle: Turn the screen off");
    let then = m.0.borrow().person.then;
    act(&mut h, "Then turn the screen off after: 30 min");
    assert_eq!(m.0.borrow().person.then, then, "no second delay without the saver");
    assert!(has_control(&h.record(), "Sign-in screen: when idle"));
    act(&mut h, "Sign-in screen: when idle: Do nothing");
    assert_eq!(m.0.borrow().signin.first, 0);
    assert_eq!(audits(&m.0).last().unwrap().0, "settings.screensaver.signin");
    let plain = MemScreensaver::new();
    plain.0.borrow_mut().base.admin = false;
    let mut h2 = host(Box::new(ScreensaverPanel::new(Box::new(plain))), 1280, 2400);
    assert!(!has_control(&h2.record(), "Sign-in screen: when idle: Do nothing"));
}

#[test]
fn screensaver_a_guest_uses_the_standard_choices_can_preview_and_cannot_lock() {
    let m = MemScreensaver::new();
    m.0.borrow_mut().base.guest = true;
    let mut h = host(Box::new(ScreensaverPanel::new(Box::new(m.clone()))), 1280, 2400);
    assert!(says(&mut h, "Guests use the standard choices"));
    act(&mut h, "Idle for: 30 min");
    assert_eq!(m.0.borrow().person, Saver::default());
    act(&mut h, "Preview now");
    assert_eq!(m.0.borrow().previewed, 1);
    act(&mut h, "Lock now");
    assert_eq!(m.0.borrow().locked, 0);
    // a person who signs in locks
    let m = MemScreensaver::new();
    let mut h = host(Box::new(ScreensaverPanel::new(Box::new(m.clone()))), 1280, 2400);
    act(&mut h, "Lock now");
    assert_eq!(m.0.borrow().locked, 1);
    assert!(says(&mut h, "Locking the screen."));
    m.0.borrow_mut().base.guest = true;
    act(&mut h, "Lock now");
    assert!(says(&mut h, "Guests have no password to lock with."));
    assert_eq!(m.0.borrow().locked, 1);
}

// ---- Accessibility ----

#[test]
fn accessibility_every_switch_saves_the_choice_and_audits_it() {
    let m = MemAccess::new();
    let mut h = host(Box::new(AccessPanel::new(Box::new(m.clone()))), 1280, 2400);
    for (name, what) in [("Screen reader", "screen reader"), ("High contrast", "high contrast on"), ("Large mouse pointer", "large pointer"), ("Big focus ring", "big focus ring"), ("Reduce motion", "reduce motion"), ("Sticky keys", "sticky keys"), ("Typing echo", "typing echo"), ("Braille display", "braille display"), ("Contracted braille", "braille grade"), ("Read messages and errors aloud", "speak notices")] {
        act(&mut h, name);
        assert_eq!(audits(&m.0).last().unwrap(), &("settings.accessibility".to_string(), what.to_string()), "{name}");
    }
    let a = m.0.borrow().access.clone();
    assert!(a.screen_reader && a.high_contrast && a.large_pointer && a.big_ring && a.reduce_motion && a.sticky_keys && a.typing_echo && a.braille && a.braille_contracted && a.speak_notices);
    act(&mut h, "Slow keys: 500 ms");
    assert_eq!(SLOW_KEYS[m.0.borrow().access.slow_keys], 500);
    assert_eq!(audits(&m.0).last().unwrap().1, "slow keys 500 ms");
    act(&mut h, "Text size: Large 125%");
    assert_eq!(m.0.borrow().level, 2);
}

#[test]
fn accessibility_a_reader_without_a_voice_is_said_and_a_failed_save_leaves_the_switch_off() {
    let m = MemAccess::new();
    m.0.borrow_mut().voice = false;
    let mut h = host(Box::new(AccessPanel::new(Box::new(m.clone()))), 1280, 2400);
    act(&mut h, "Screen reader");
    assert!(says(&mut h, "no reading voice is installed"));
    assert!(m.0.borrow().access.screen_reader, "it is saved, so the reader speaks as soon as a voice is there");
    m.0.borrow_mut().base.fail = Some("The settings file is busy.".into());
    act(&mut h, "Sticky keys");
    assert!(says(&mut h, "The settings file is busy."));
    assert!(!m.0.borrow().access.sticky_keys);
}

#[test]
fn accessibility_the_test_voice_speaks_or_says_why_not() {
    let m = MemAccess::new();
    let mut h = host(Box::new(AccessPanel::new(Box::new(m.clone()))), 1280, 2400);
    act(&mut h, "Test the voice");
    assert_eq!(m.0.borrow().spoken, 1);
    assert!(says(&mut h, "Speaking a test sentence."));
    m.0.borrow_mut().base.fail = Some("the speech engine is busy".into());
    act(&mut h, "Test the voice");
    assert!(says(&mut h, "The voice could not speak: the speech engine is busy"));
}

#[test]
fn accessibility_the_keyboard_walks_the_rows_and_flips_a_switch() {
    let m = MemAccess::new();
    let mut h = host(Box::new(AccessPanel::new(Box::new(m.clone()))), 1280, 2400);
    h.record();
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(m.0.borrow().access.screen_reader, "Enter flips the row the keyboard is on");
    h.event(&UiEvent::Key(UiKey::Down));
    h.event(&UiEvent::Key(UiKey::Char(' ')));
    assert!(m.0.borrow().access.speak_notices);
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the panels of the area run their own tools through `SettingsPanel::run_tool` ----

#[test]
fn accessibility_tools_say_the_choices_and_switch_one_the_way_the_row_does_and_audit_it() {
    let m = MemAccess::new();
    let mut p = AccessPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("accessibility_status", "{}").unwrap();
    assert!(said.contains("Screen reader: off") && said.contains("High contrast: off") && said.contains("Slow keys: off") && said.contains("Text size: Normal 100%"), "{said}");
    p.run_tool("accessibility_set", r#"{"option":"high contrast","on":true}"#).unwrap();
    assert!(m.0.borrow().access.high_contrast);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.accessibility".to_string(), "high contrast on".to_string()), "the same audit line as the switch");
    p.run_tool("accessibility_set", r#"{"option":"slow keys","ms":500}"#).unwrap();
    assert_eq!(SLOW_KEYS[m.0.borrow().access.slow_keys], 500);
    assert!(p.run_tool("accessibility_set", r#"{"option":"slow keys","ms":123}"#).is_err(), "only the steps the page offers");
    p.run_tool("accessibility_set", r#"{"option":"text size","size":"Large 125%"}"#).unwrap();
    assert_eq!(m.0.borrow().level, 2);
    assert!(p.run_tool("accessibility_set", r#"{"option":"nothing such","on":true}"#).is_err());
    assert!(p.run_tool("accessibility_set", r#"{"option":"reader"}"#).is_err(), "a switch needs on");
    let n = audits(&m.0).len();
    p.run_tool("accessibility_set", r#"{"option":"high contrast","on":true}"#).unwrap();
    assert_eq!(audits(&m.0).len(), n, "the state it already has changes and audits nothing");
    m.0.borrow_mut().base.fail = Some("The settings file is busy.".into());
    assert!(p.run_tool("accessibility_set", r#"{"option":"sticky keys","on":true}"#).unwrap_err().contains("busy"));
    assert!(!m.0.borrow().access.sticky_keys);
}

#[test]
fn screensaver_tools_say_the_choices_and_set_them_by_minutes_and_names_for_the_person_only() {
    let m = MemScreensaver::new();
    let mut p = ScreensaverPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("screensaver_status", "{}").unwrap();
    assert!(said.contains("Screen saver") && said.contains("10 min") && said.contains("Logo"), "{said}");
    assert!(p.run_tool("lock_screen_status", "{}").unwrap().contains("never"));
    p.run_tool("screensaver_set", r#"{"after_min":30,"style":"Stars","dim_pct":50,"battery_shorter":false}"#).unwrap();
    let s = m.0.borrow().person.clone();
    assert_eq!((AFTER[s.after], STYLES[s.style], DIM[s.dim], s.battery_shorter), (30, "Stars", 50, false));
    let a = audits(&m.0);
    assert!(a.contains(&("settings.screensaver".to_string(), "idle for: 30 min".to_string())) && a.contains(&("settings.screensaver".to_string(), "style: Stars".to_string())));
    assert!(p.run_tool("screensaver_set", r#"{"after_min":7}"#).is_err(), "a delay the page does not offer is refused and nothing changes");
    assert!(p.run_tool("screensaver_set", r#"{"first":"Turn the screen off","then_off_min":5}"#).is_err(), "the second delay needs the saver");
    assert!(p.run_tool("screensaver_set", "{}").is_err(), "a call that names nothing is refused");
    p.run_tool("lock_screen_set_auto", r#"{"minutes":15}"#).unwrap();
    assert_eq!(AUTO_LOCK[m.0.borrow().auto_lock], 15);
    assert!(audits(&m.0).contains(&("settings.lockscreen".to_string(), "automatic lock: 15 min".to_string())));
    assert!(p.run_tool("lock_screen_set_auto", r#"{"minutes":11}"#).is_err());
    assert!(p.run_tool("lock_screen_status", "{}").unwrap().contains("15 min"));
    // the two that do something at once stay with the core's own tools (a card, one audit line)
    for t in ["screensaver_preview", "lock_screen"] {
        assert!(p.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
    assert_eq!((m.0.borrow().locked, m.0.borrow().previewed), (0, 0));
    m.0.borrow_mut().base.guest = true;
    assert!(p.run_tool("screensaver_set", r#"{"after_min":5}"#).unwrap_err().contains("Guests"));
}

#[test]
fn display_tools_list_the_themes_and_choose_one_by_name_and_audit_it() {
    let m = MemDisplay::new();
    let mut p = DisplayPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("display_themes", "{}").unwrap();
    assert!(said.contains("Dark (in use)") && said.contains("Light") && said.contains("High contrast"), "{said}");
    p.run_tool("display_theme_set", r#"{"theme":"light"}"#).unwrap();
    assert_eq!(m.0.borrow().theme, 1);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.theme".to_string(), "Light".to_string()));
    assert!(p.run_tool("display_theme_set", r#"{"theme":"neon"}"#).unwrap_err().contains("Dark"), "the refusal names the themes there are");
    assert_eq!(m.0.borrow().theme, 1);
    let n = audits(&m.0).len();
    p.run_tool("display_theme_set", r#"{"theme":"Light"}"#).unwrap();
    assert_eq!(audits(&m.0).len(), n, "the theme it already has changes and audits nothing");
}

// ---- F-SDK-7498 (lane W4-W2, 2026-12-02, test first): a core that did not serve the monitors is not "none answers" ----

#[test]
fn displays_a_core_that_did_not_serve_the_monitors_is_said_so_and_is_not_shown_as_none_answers() {
    let m = MemDisplays::new();
    m.0.borrow_mut().mons_unserved = true;
    m.0.borrow_mut().mons = vec![Monitor { id: "i2c-4".into(), label: "Dell U2720Q".into(), percent: Ok(50), chosen: false }];
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    act(&mut h, "Look at monitors");
    assert!(says(&mut h, "Cannot read the monitors from the core") && says(&mut h, "does not mean none answers"), "{:?}", h.record().texts());
    assert!(!says(&mut h, "(DDC/CI): none answers."), "an unserved core is not an empty list");
    assert!(!says(&mut h, "Dell U2720Q"), "nothing is listed from a core that did not answer");
    // the core serves it now: Look at monitors again reads the list
    m.0.borrow_mut().mons_unserved = false;
    act(&mut h, "Look at monitors");
    assert!(says(&mut h, "Dell U2720Q: 50%") && !says(&mut h, "Cannot read the monitors"));
    // served and empty keeps the old words
    m.0.borrow_mut().mons.clear();
    act(&mut h, "Look at monitors");
    assert!(says(&mut h, "(DDC/CI): none answers."), "{:?}", h.record().texts());
}

// ---- F-SDK-2900 (lane W9, test first): the Displays page runs its tools through `SettingsPanel::run_tool` ----
/// The tools answer what the buttons do: the same port calls, the same administrator check and the same audit lines; a refused change says why.
#[test]
fn displays_the_host_runs_the_display_tools_through_run_tool() {
    let m = MemDisplays::new();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    let p = &mut h.app.0;
    assert!(p.runs_tools());
    assert!(p.run_tool("displays_status", "{}").unwrap().contains("drives each display"));
    p.run_tool("displays_look_again", "{}").unwrap();
    assert_eq!(m.0.borrow().looked, 1);
    p.run_tool("displays_size_set", r#"{"output":"DP-1","width":1280,"height":720}"#).unwrap();
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.resolution".to_string(), "DP-1 1280x720".to_string()));
    assert!(p.run_tool("displays_size_set", r#"{"output":"DP-1"}"#).is_err(), "the size needs width and height");
    m.0.borrow_mut().mons = vec![Monitor { id: "m1".into(), label: "Left".into(), percent: Ok(40), chosen: false }];
    assert!(p.run_tool("monitor_brightness", "{}").unwrap().contains("m1"));
    assert!(p.run_tool("monitor_brightness_set", r#"{"percent":60}"#).is_err(), "choose a monitor first");
    p.run_tool("monitor_choose", r#"{"id":"m1"}"#).unwrap();
    p.run_tool("monitor_brightness_set", r#"{"percent":60}"#).unwrap();
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.monitor_brightness".to_string(), "60%".to_string()));
    m.0.borrow_mut().base.admin = false;
    assert!(p.run_tool("displays_size_set", r#"{"output":"DP-1","width":800,"height":600}"#).is_err(), "only an administrator changes the displays");
    assert!(p.run_tool("nothing", "{}").is_err());
}

// ---- a page with many buttons: the main ones and "More" (owner 2026-12-06) ----

#[test]
fn a_page_with_many_buttons_shows_its_main_ones_and_a_more_button_that_opens_the_rest_without_overlap() {
    for (w, hgt, scale) in [(1280u32, 1800u32, 1.0f32), (360, 2400, 1.0), (360, 3000, 3.0)] {
        let mut h = host(Box::new(DisplaysPanel::new(Box::new(MemDisplays::new()))), w, hgt);
        h.text_scale = scale;
        h.resize(w as f32, hgt as f32);
        let l = h.record();
        assert!(has_control(&l, "More"), "{w}x{hgt} x{scale}: {:?}", l.texts());
        assert!(!has_control(&l, "Identify"), "{w}: the rest is behind More");
        let more = action_of(&l, "More");
        h.event(&UiEvent::Action(more));
        let l = h.record();
        assert!(has_control(&l, "Identify"), "{w}: More opens the rest");
        let hits: Vec<(iyakki_ui_sdk::geom::Rect, u32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0 && x.action != 100).then(|| (*r, x.action, x.name.clone())) } else { None }).collect();
        for (r, _, n) in &hits {
            assert!(r.x >= -0.5 && r.x + r.w <= w as f32 + 0.5, "{w} x{scale}: {n} runs off the side {r:?}");
        }
        for (i, a) in hits.iter().enumerate() {
            for b in hits.iter().skip(i + 1) {
                if a.1 == b.1 { continue; }
                let ox = (a.0.right().min(b.0.right()) - a.0.x.max(b.0.x)).max(0.0);
                let oy = (a.0.bottom().min(b.0.bottom()) - a.0.y.max(b.0.y)).max(0.0);
                assert!(ox * oy < 4.0, "{w} x{scale}: `{}` and `{}` overlap", a.2, b.2);
            }
        }
    }
}

// ---- the Settings look: rows in one rounded group under a bold heading (owner 2026-12-06) ----

fn laid_out(h: &mut Host<PanelApp>, w: u32, what: &str) {
    let l = h.record();
    let hits: Vec<(iyakki_ui_sdk::geom::Rect, u32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0 && x.action != 100).then(|| (*r, x.action, x.name.clone())) } else { None }).collect();
    for (r, _, n) in &hits {
        assert!(r.x >= -0.5 && r.x + r.w <= w as f32 + 0.5, "{what} {w}: {n} runs off the side {r:?}");
        assert!(r.w >= 20.0 && r.h >= 20.0, "{what} {w}: {n} is too small");
    }
    for (i, a) in hits.iter().enumerate() {
        for b in hits.iter().skip(i + 1) {
            if a.1 == b.1 {
                continue;
            }
            let ox = (a.0.right().min(b.0.right()) - a.0.x.max(b.0.x)).max(0.0);
            let oy = (a.0.bottom().min(b.0.bottom()) - a.0.y.max(b.0.y)).max(0.0);
            assert!(ox * oy < 4.0, "{what} {w}: `{}` and `{}` overlap", a.2, b.2);
        }
    }
}

#[test]
fn a_choice_is_a_row_with_its_value_and_a_chevron_its_options_open_under_it_one_is_picked_and_it_closes() {
    let mut h = host(Box::new(DisplayPanel::new(Box::new(MemDisplay::new()))), 1280, 3000);
    let l = h.record();
    let row = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == "Text and button size" && x.action != 0).then(|| x.value.clone()) } else { None }).expect("the choice is a row");
    assert!(!row.is_empty(), "the value now chosen is shown");
    assert!(!has_control(&l, "Text and button size: Large 125%"), "the options are closed");
    act(&mut h, "Text and button size");
    assert!(has_control(&h.record(), "Text and button size: Large 125%"), "the options are open under the row");
    act(&mut h, "Text and button size: Large 125%");
    assert!(!has_control(&h.record(), "Text and button size: Large 125%"), "the choice closed after the pick");
}

#[test]
fn escape_closes_an_open_choice_first_and_then_leaves() {
    let mut h = host(Box::new(DisplayPanel::new(Box::new(MemDisplay::new()))), 1280, 3000);
    act(&mut h, "Text and button size");
    assert!(has_control(&h.record(), "Text and button size: Large 125%"));
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay);
    assert!(!has_control(&h.record(), "Text and button size: Large 125%"));
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
}

#[test]
fn the_settings_rows_fit_at_three_sizes_and_text_3x_also_with_a_choice_open() {
    for (w, hgt) in [(1280u32, 3000u32), (800, 3000), (360, 4000)] {
        for scale in [1.0f32, 3.0] {
            let mut h = host(Box::new(DisplayPanel::new(Box::new(MemDisplay::new()))), w, hgt);
            h.text_scale = scale;
            h.resize(w as f32, hgt as f32);
            laid_out(&mut h, w, "rows");
            act(&mut h, "Text and button size");
            laid_out(&mut h, w, "open choice");
        }
    }
}

#[test]
fn the_brightness_track_is_dragged_by_a_press_and_the_moves_after_it_and_the_page_does_not_scroll_with_that_finger() {
    use iyakki_ui_sdk::canvas::Role;
    use iyakki_ui_sdk::event::{Phase, Pointer};
    let m = MemDisplay::new();
    let mut h = host(Box::new(DisplayPanel::new(Box::new(m.clone()))), 1280, 1400);
    let l = h.record();
    let r = l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { (x.role == Role::Slider && x.name == "Brightness").then_some(*r) } else { None }).expect("the brightness has a track");
    let at = |f: f32, phase| Pointer { id: 0, x: r.x + r.w * f, y: r.y + r.h / 2.0, phase, t_ms: 0 };
    h.pointer(at(0.9, Phase::Down));
    let high = m.0.borrow().brightness.expect("a press sets the brightness");
    h.record();
    h.pointer(at(0.1, Phase::Move));
    let low = m.0.borrow().brightness.expect("the drag carries on");
    assert!(low < high, "{low} against {high}");
    h.pointer(at(0.1, Phase::Up));
}

// ---- Displays: a group per monitor and the arrangement as tiles (F-SET-41) ----

#[test]
fn displays_each_monitor_has_its_own_group_with_its_name_and_its_size_and_place_rows_and_the_features_choice_stands_apart() {
    let m = MemDisplays::new();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    let l = h.record();
    let t = l.texts();
    assert!(t.iter().any(|x| x.starts_with("Display 1") && x.contains("HDMI-A-1")), "{t:?}");
    assert!(t.iter().any(|x| x.starts_with("Display 2") && x.contains("DP-1")), "{t:?}");
    assert_eq!(t.iter().filter(|x| **x == "Size").count(), 2, "one size row in each monitor's group: {t:?}");
    assert!(has_control(&l, "DP-1: size"), "the row keeps its full name for a screen reader and the tools");
}

#[test]
fn displays_a_tile_of_the_picture_is_a_button_that_makes_that_display_the_main_one_in_the_draft() {
    use iyakki_ui_sdk::canvas::Role;
    let m = MemDisplays::new();
    let mut h = host(Box::new(DisplaysPanel::new(Box::new(m.clone()))), 1280, 1800);
    let l = h.record();
    let tile = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == "display 2 DP-1").then(|| (x.role, x.action)) } else { None }).expect("tile");
    assert_eq!(tile.0, Role::Button);
    assert_ne!(tile.1, 0);
    act(&mut h, "display 2 DP-1");
    assert!(says(&mut h, "DP-1 will be the main display (not applied yet)."));
    assert!(m.0.borrow().applied.is_empty(), "a tile only edits the draft");
}

#[test]
fn displays_the_tiles_and_the_groups_fit_at_three_sizes_and_text_3x() {
    for (w, hgt) in [(1280u32, 3000u32), (800, 3000), (360, 4000)] {
        for scale in [1.0f32, 3.0] {
            let mut h = host(Box::new(DisplaysPanel::new(Box::new(MemDisplays::new()))), w, hgt);
            h.text_scale = scale;
            h.resize(w as f32, hgt as f32);
            laid_out(&mut h, w, "displays");
        }
    }
}
