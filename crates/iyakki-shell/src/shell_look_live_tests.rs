//! A Look taken in Settings reaches the SDK apps (F-SDK-817, KI-1093): the real path, end to end. The person takes a Look on the Look page (the
//! Settings adapter's own port), the shell reads it at its next heartbeat, and the Radio and Settings tiles draw with the flavour's colours and the
//! Material shapes in the very next frame. Fake shell events only; the frame is read as display-list text, the way a client draws it.
use super::tests::*;
use super::*;
use iyakki_uikit::look_registry;
use iyakki_uikit::skins::MATERIAL_FLAVOURS;
use iyakki_uikit::theme::{Theme, ThemeId};
use std::collections::BTreeMap;

fn choose(sh: &Shell, text: &str) {
    sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, text).unwrap();
}

fn drawn(sh: &mut Shell, g: &mut Gfx) -> String {
    sh.render(g);
    let cx = sh.cx_for_test().unwrap();
    let (w, h) = sh.size;
    match &mut sh.screen {
        Screen::App(a, _) => a.list_frame(w as f32, h as f32, &cx).unwrap_or_default(),
        _ => panic!("no app is open"),
    }
}

/// The hex of a colour as the display list writes it.
fn hex(c: [u8; 4]) -> String {
    format!("{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
}

/// Sign in, take the Look called `name` on the Look page's real port, let the shell see it, and draw `app`.
fn take_look(tag: &str, name: &str, app: PApp) -> String {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    choose(&sh, "settings radio");
    let cx = sh.cx_for_test().unwrap();
    let mut port = iyakki_apps::apps::sdk_apps::look_appearance_port(&cx);
    let (names, _) = port.choice("look");
    let i = names.iter().position(|n| n == name).unwrap_or_else(|| panic!("{name} is not on the Look page: {names:?}"));
    port.set_choice("look", i).unwrap();
    // the heartbeat reads the Look; the beats after it read the display files the page wrote: the Look must survive them
    for _ in 0..40 {
        sh.handle(&Event::Tick);
    }
    sh.resize_for_test(1280, 800);
    sh.open_for_test(app);
    let mut g = Gfx::new(1280, 800);
    drawn(&mut sh, &mut g)
}

/// The colours the list draws with, counted.
fn colours(dl: &str) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for w in dl.split_whitespace() {
        if w.len() == 8 && w.bytes().all(|b| b.is_ascii_hexdigit()) {
            *m.entry(w.to_string()).or_default() += 1;
        }
    }
    m
}

fn flavour(key: &str) -> iyakki_uikit::look::Look {
    iyakki_uikit::skins::shipped().into_iter().find(|(k, _)| k == key).unwrap().1.unwrap().look
}

fn dark() -> Theme {
    *ThemeId::Dark.theme()
}

#[test]
fn every_material_flavour_taken_in_settings_colours_the_radio_tile() {
    let plain = take_look("lookl-plain", "Default", PApp::Radio);
    assert!(colours(&plain).contains_key(&hex(dark().cyan)), "the default Look draws the theme's cyan: {:?}", colours(&plain));
    for (i, key) in MATERIAL_FLAVOURS.iter().enumerate() {
        let look = flavour(key);
        let dl = take_look(&format!("lookl-radio{i}"), &look.name, PApp::Radio);
        let c = colours(&dl);
        let t = &look.theme;
        assert!(c.contains_key(&hex(t.accent)), "{}: the flavour's accent is drawn: {c:?}", look.name);
        assert!(c.contains_key(&hex(t.text)), "{}: the flavour's text colour is drawn: {c:?}", look.name);
        for dead in [hex(dark().cyan), hex(dark().magenta)] {
            assert!(!c.contains_key(&dead) || dead == hex(t.accent), "{}: the default Look's {dead} is still drawn: {c:?}", look.name);
        }
        assert_ne!(dl, plain, "{}: the frame changed", look.name);
    }
}

#[test]
fn every_material_flavour_taken_in_settings_colours_the_settings_tile() {
    let plain = take_look("lookl-splain", "Default", PApp::Settings);
    for (i, key) in MATERIAL_FLAVOURS.iter().enumerate() {
        let look = flavour(key);
        let dl = take_look(&format!("lookl-set{i}"), &look.name, PApp::Settings);
        let c = colours(&dl);
        let t = &look.theme;
        for (what, col) in [("text", t.text), ("card", t.card)] {
            assert!(c.contains_key(&hex(col)), "{}: the flavour's {what} colour {} is drawn: {c:?}", look.name, hex(col));
        }
        assert_ne!(dl, plain, "{}: the frame changed", look.name);
        assert!(!c.contains_key(&hex(dark().text)) || hex(dark().text) == hex(t.text), "{}: the default text colour is still drawn", look.name);
    }
}

/// The corner radii the frame draws with (the sixth word of a rounded rectangle or an outline).
fn radii(dl: &str) -> std::collections::BTreeSet<String> {
    dl.lines().filter(|l| l.starts_with("rrect") || l.starts_with("outline")).filter_map(|l| l.split(' ').nth(5).map(String::from)).collect()
}

#[test]
fn every_material_flavour_draws_the_material_shapes_in_both_tiles() {
    for app in [PApp::Radio, PApp::Settings] {
        let plain = radii(&take_look(&format!("lookl-shape-p{}", app as u8), "Default", app));
        for (i, key) in MATERIAL_FLAVOURS.iter().enumerate() {
            let look = flavour(key);
            let mine = radii(&take_look(&format!("lookl-shape{}{}", app as u8, i), &look.name, app));
            assert!(mine.difference(&plain).next().is_some(), "{} {app:?}: no corner radius the default Look does not draw (default {plain:?}, flavour {mine:?})", look.name);
        }
    }
}

/// The golden of the Settings tile in Material gold, taken the real way: written out in the failure message when the file is missing, compared exactly
/// otherwise.
#[test]
fn golden_settings_tile_in_material_gold_taken_in_settings() {
    let dl = take_look("lookl-golden", "Material gold", PApp::Settings);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/look-live/material-gold-settings.txt");
    match std::fs::read_to_string(&path) {
        Ok(want) => {
            // the Settings page also shows live figures of the machine (memory in GiB, the stall percentages): they move from run to run
            let steady = |s: &str| s.trim_end().lines().filter(|l| !l.contains("GiB") && !l.contains("stall")).collect::<Vec<_>>().join("\n");
            assert_eq!(steady(&dl), steady(&want), "the Settings tile in Material gold changed: {}", path.display())
        }
        Err(_) => panic!("no golden file {}; its text:\n<<<GOLDEN\n{dl}\nGOLDEN>>>", path.display()),
    }
}

#[test]
fn the_look_in_force_is_the_one_the_sdk_tiles_are_given() {
    take_look("lookl-active", "Material gold", PApp::Radio);
    let a = look_registry::active();
    assert_eq!(a.surface.chrome, iyakki_uikit::look::Chrome::Material);
    assert_eq!(a.name, "Material gold");
}
