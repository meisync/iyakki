//! One meaning of Back inside tiles with sub-pages (F-SHELL-69): for a tile that opts in (`App::back_steps_up`), the header's Back is
//! delivered to it as its own "up one level" key (Esc) and leaves the tile only from the top level. Tiles that do not opt in keep leaving
//! at once. A fake tile with two levels tests the rule apart from any real tile; the Settings tile is then tried for real.

use std::cell::Cell;
use std::rc::Rc;

use super::tests::*;
use super::*;
use crate::apps::{App, AppCx};

/// A tile `depth` levels deep: Esc goes up one level and leaves from the top.
struct Levels {
    depth: Rc<Cell<u32>>,
    opted_in: bool,
}

impl App for Levels {
    fn title(&self) -> &'static str {
        "LEVELS"
    }
    fn icon(&self) -> crate::gfx::Icon {
        crate::gfx::Icon::Clipboard
    }
    fn accent(&self) -> [u8; 4] {
        [80, 160, 220, 255]
    }
    fn hint(&self) -> String {
        "Esc goes up".into()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        if matches!(ev, Event::Key(Key::Esc)) {
            if self.depth.get() == 0 {
                return Flow::Back;
            }
            self.depth.set(self.depth.get() - 1);
        }
        Flow::Stay
    }
    fn back_steps_up(&self) -> bool {
        self.opted_in
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
}

fn rig(tag: &str, depth: u32, opted_in: bool) -> (Shell, Rc<Cell<u32>>) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    let d = Rc::new(Cell::new(depth));
    sh.screen = Screen::App(Box::new(Levels { depth: d.clone(), opted_in }), PApp::Sample);
    sh.render(&mut Gfx::new(1280, 720));
    (sh, d)
}

#[test]
fn the_header_back_steps_up_one_level_at_a_time_and_leaves_from_the_top() {
    let (mut sh, depth) = rig("bl-steps", 2, true);
    for want in [1, 0] {
        sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
        assert_eq!((sh.screen_name().as_str(), depth.get()), ("app:sample", want), "one level up, still in the tile");
    }
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!(sh.screen_name().as_str(), "launcher", "from the top level Back leaves the tile");
}

#[test]
fn a_tile_that_does_not_opt_in_is_left_at_once_as_before() {
    let (mut sh, depth) = rig("bl-plain", 2, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!((sh.screen_name().as_str(), depth.get()), ("launcher", 2));
}

#[test]
fn a_click_on_the_back_rectangle_steps_up_the_same_way() {
    let (mut sh, depth) = rig("bl-click", 1, true);
    let r = back_rect(1280, scale_for(1280, 720));
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
    assert_eq!((sh.screen_name().as_str(), depth.get()), ("app:sample", 0));
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
    assert_eq!(sh.screen_name().as_str(), "launcher");
}

#[test]
fn the_settings_tile_on_a_narrow_screen_goes_from_a_page_to_the_list_and_then_out_with_the_header_back() {
    let (mut sh, _) = shell_with_users("bl-settings");
    login(&mut sh, "root", "rootpass12");
    // F-SDK-7503: the SDK Settings is the default; this test is about the classic tile, so the person went back to it
    sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, "classic-settings").unwrap();
    sh.open(PApp::Settings);
    let cx = sh.cx().expect("signed in");
    if let Screen::App(app, _) = &mut sh.screen {
        app.open_item("tab:time", &cx);
    }
    sh.render(&mut Gfx::new(480, 800));
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!(sh.screen_name().as_str(), "app:settings", "a page of Settings: Back goes up to the list first");
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!(sh.screen_name().as_str(), "launcher", "then the next Back leaves");
}

/// F-SHELL-69: names of buttons on a screen that appear twice with a different effect (the header's Back and an in-page "Back" that does
/// something else was the case that started this). Only the names the header owns (`CHROME_NAMES`) are compared: a list repeats "Open",
/// "Remove" or a day number on every row by design (found by running this over all tiles: USERS, SETTINGS, RADIO, CALENDAR, STORE).
const CHROME_NAMES: [&str; 3] = ["Back", "Home", "Close"];

fn same_name_different_effect(hits: &[crate::ui::Hit]) -> Vec<String> {
    let mut seen: std::collections::BTreeMap<&str, &Event> = std::collections::BTreeMap::new();
    let mut bad = Vec::new();
    for h in hits.iter().filter(|h| CHROME_NAMES.contains(&h.label.as_str())) {
        match seen.get(h.label.as_str()) {
            Some(prev) if **prev != h.ev => bad.push(h.label.clone()),
            _ => {
                seen.insert(h.label.as_str(), &h.ev);
            }
        }
    }
    bad.sort();
    bad.dedup();
    bad
}

#[test]
fn the_detector_finds_two_buttons_with_one_name_and_different_effects() {
    let r = R::new(0.0, 0.0, 10.0, 10.0);
    let hit = |label: &str, ev: Event| crate::ui::Hit { rect: r, ev, label: label.into(), release: false, passive: false };
    assert!(same_name_different_effect(&[hit("Back", Event::Tab(1)), hit("Save", Event::Tab(2))]).is_empty());
    assert!(same_name_different_effect(&[hit("Back", Event::Tab(1)), hit("Back", Event::Tab(1))]).is_empty(), "the same effect twice is one meaning");
    assert_eq!(same_name_different_effect(&[hit("Back", Event::Tab(1)), hit("Back", Event::Key(Key::Char('b')))]), vec!["Back".to_string()]);
}

#[test]
fn no_tile_shows_two_buttons_with_one_name_and_different_effects_on_its_first_screen() {
    let (mut sh, _) = shell_with_users("bl-samename");
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "root", "rootpass12");
    let mut found = Vec::new();
    for (app, label) in tiles_for_test() {
        sh.open(app);
        if !matches!(sh.screen, Screen::App(..)) {
            sh.screen = Screen::Launcher;
            continue;
        }
        sh.render(&mut g);
        let bad = same_name_different_effect(sh.hits());
        if !bad.is_empty() {
            found.push(format!("{label}: {bad:?}"));
        }
    }
    assert!(found.is_empty(), "same name, different effect: {found:?}");
}

#[test]
fn the_tiles_own_esc_steps_up_like_the_header_back_and_extra_backs_stay_on_the_launcher() {
    let (mut sh, depth) = rig("bl-esc", 1, true);
    sh.handle(&Event::Key(Key::Esc));
    assert_eq!((sh.screen_name().as_str(), depth.get()), ("app:sample", 0), "Esc is the same one level up");
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!(sh.screen_name().as_str(), "launcher");
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!(sh.screen_name().as_str(), "launcher", "a second Back does not break the launcher");
}

#[test]
fn the_detector_compares_only_the_names_the_header_owns_and_is_quiet_on_an_empty_screen() {
    let r = R::new(0.0, 0.0, 10.0, 10.0);
    let hit = |label: &str, ev: Event| crate::ui::Hit { rect: r, ev, label: label.into(), release: false, passive: false };
    assert!(same_name_different_effect(&[]).is_empty());
    assert!(same_name_different_effect(&[hit("Open", Event::Tab(1)), hit("Open", Event::Tab(2))]).is_empty(), "a list repeats Open by design");
    let two = same_name_different_effect(&[hit("Home", Event::Tab(1)), hit("Home", Event::Tab(2)), hit("Close", Event::Tab(3)), hit("Close", Event::Tab(4)), hit("Close", Event::Tab(5))]);
    assert_eq!(two, vec!["Close".to_string(), "Home".to_string()], "sorted, each name once");
}

/// F-SHELL-69 (impl lane 2026-12-09): the detector over every PAGE of the classic Settings tile, not only its first screen. Each page is opened the way
/// another part of the shell does (`open_item("tab:NAME")`), drawn at 1280x720 and 480x800, and no name the header owns (Back, Home, Close) may stand
/// on two buttons with two effects. A page that does not exist for this machine stays on the first one, which is checked too.
#[test]
fn no_page_of_the_classic_settings_tile_shows_two_buttons_with_one_name_and_different_effects() {
    let names = [
        "overview", "network", "bluetooth", "display", "sound", "keyboard", "systemsounds", "storage", "time", "battery", "assistant", "router", "fleet",
        "geminivoice", "alexa", "power", "radio", "accessibility", "appearance", "encryptedhome", "computer", "hostname", "crashlog", "startup", "updates",
        "models", "homelayout", "views", "cloud", "cloudaccess", "developer", "git", "shares", "backup", "firewall", "vpn", "remote", "vault", "browser",
        "devcluster", "notifications", "appaccess", "appevents", "clusters",
    ];
    let (mut sh, _) = shell_with_users("bl-settings-pages");
    login(&mut sh, "root", "rootpass12");
    sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, "classic-settings").unwrap();
    let mut found = Vec::new();
    let mut drawn = 0;
    for (w, h) in [(1280u32, 720u32), (480, 800)] {
        sh.resize_for_test(w, h);
        let mut g = Gfx::new(w, h);
        for name in names {
            sh.open(PApp::Settings);
            let cx = sh.cx().expect("signed in");
            if let Screen::App(app, _) = &mut sh.screen {
                app.open_item(&format!("tab:{name}"), &cx);
            } else {
                continue;
            }
            sh.render(&mut g);
            drawn += 1;
            let bad = same_name_different_effect(sh.hits());
            if !bad.is_empty() {
                found.push(format!("{name} at {w}x{h}: {bad:?}"));
            }
            sh.screen = Screen::Launcher;
        }
    }
    assert!(drawn >= names.len(), "every page was drawn at both sizes: {drawn}");
    assert!(found.is_empty(), "same name, different effect on a page: {found:?}");
}
