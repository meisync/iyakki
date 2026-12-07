//! F-SDK-803: the Dialogs page of the bench, its Theme and Skin choosers and the grid of every footer in every theme with every skin.

use super::*;

fn open_dialogs_state(h: &mut Host<WidgetsApp>, state: usize) {
    open(h, "dialogs");
    h.app.state = state;
    h.app.rebuild_demo();
    h.record();
}

fn gradients(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Gradient(..))).count()
}

#[test]
fn the_options_form_offers_a_theme_chooser_with_a_custom_theme_and_a_skin_chooser_and_each_changes_the_sample_at_once() {
    let port = MemReports::new();
    let mut h = host(&port);
    open_dialogs_state(&mut h, 0);
    // the chooser offers a field for each
    tap(&mut h, "Options");
    let names: Vec<String> = h.record().a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n.contains("Theme of the sample")) && names.iter().any(|n| n.contains("Skin of the sample")), "{names:?}");
    h.key(UiKey::Esc, Mods::NONE);
    // a dialog open in the sample is drawn with the chosen skin
    tap(&mut h, "Save / Cancel");
    h.app.skin = 1;
    let classic = h.record();
    h.app.skin = 3;
    let fut = h.record();
    assert!(gradients(&fut) > gradients(&classic), "the futuristic skin draws a band that the classic one does not");
    // a theme and a skin are chosen independently: the custom theme from data with the skin of the sample
    h.app.switches.look = 4;
    let custom = h.record();
    assert_ne!(custom, fut, "the theme changed");
    assert_eq!(gradients(&custom), gradients(&fut), "the skin stayed");
    h.app.switches.look = 3;
    assert_ne!(h.record(), custom, "high contrast is a theme of its own");
}

#[test]
fn the_options_form_keeps_its_skin_choice_after_save() {
    let port = MemReports::new();
    let mut h = host(&port);
    tap(&mut h, "Options");
    // fields: state, text, theme, width, skin
    for _ in 0..4 {
        h.key(UiKey::Tab, Mods::NONE);
    }
    for _ in 0..3 {
        h.key(UiKey::Right, Mods::NONE);
    }
    tap(&mut h, "Save");
    assert_eq!(h.app.skin, 3);
}

#[test]
fn the_grid_state_shows_every_footer_in_every_theme_with_every_skin() {
    let port = MemReports::new();
    let mut h = host(&port);
    open_dialogs_state(&mut h, 1);
    assert_eq!(h.app.state_name(), "Theme x skin grid");
    let l = h.record();
    let t = l.texts();
    for theme in ["Dark", "Light", "High contrast", "Dusk (custom)"] {
        for skin in ["classic", "compact", "futuristic", "material"] {
            assert!(t.contains(&format!("{theme} · {skin}").as_str()), "{theme} {skin}");
        }
    }
    for label in ["OK", "Yes / No", "Save / Cancel", "Confirm / Cancel", "Close", "Delete / Keep (danger)"] {
        // "OK" and "Close" are also the word on their button
        let want = if label == "OK" || label == "Close" { 32 } else { 16 };
        assert_eq!(t.iter().filter(|x| **x == label).count(), want, "{label} once per theme and skin");
    }
    assert!(hits(&l).iter().any(|(_, x)| x.name == "Dusk (custom) theme, futuristic skin"), "each cell has a name for a screen reader");
}

#[test]
fn every_dialog_of_the_page_opens_closes_and_keeps_its_controls_named_and_big_enough_at_five_sizes_and_text_1x_and_3x() {
    let port = MemReports::new();
    for (w, hgt, touch) in SIZES {
        for scale in SCALES {
            let mut h = host_at(&port, w, hgt, touch, scale);
            open_dialogs_state(&mut h, 0);
            let m = Metrics::new(w, hgt, 1.0, scale, touch);
            let mut now = 1_000u64;
            for opener in ["Alert", "Confirm", "Destructive confirm", "List choice", "Form dialog", "Full screen", "Strict (scrim ignored)", "Long text", "OK", "Yes / No", "Save / Cancel", "Confirm / Cancel", "Close", "Delete / Keep (danger)", "Small", "Medium", "Large", "Sheet", "Busy", "Error line", "Long title", "Tall body", "Form body", "By hand: do not ask again"] {
                let l = h.record();
                if !hits(&l).iter().any(|(_, x)| x.name == opener) {
                    continue; // a button of the row that does not fit the sample at this size
                }
                tap(&mut h, opener);
                let l = h.record();
                assert!(h.app.demo_uses_esc(), "{opener} opened at {w}x{hgt} text {scale}");
                let bad = problems(&l, &m);
                assert!(bad.is_empty(), "{opener} at {w}x{hgt} text {scale}: {bad:?}");
                // a busy dialog ends its wait by itself
                for _ in 0..100 {
                    now += 40;
                    h.tick(now);
                }
                h.key(UiKey::Esc, Mods::NONE);
                h.record();
                assert!(!h.app.demo_uses_esc(), "{opener} closed at {w}x{hgt} text {scale}");
                // the exit fades for a moment; the next opener comes after it
                now += 600;
                h.tick(now);
                h.record();
            }
        }
    }
}

/// KI-1070: a dialog opened with the mouse owns the keys while the list still has the focus: Esc closes the dialog, nothing behind it moves,
/// and the next Esc is the one that goes back.
#[test]
fn esc_and_enter_reach_an_open_dialog_first_even_when_the_list_has_the_keys() {
    let port = MemReports::new();
    for (opener, enter_closes) in [("Open notice", true), ("Open confirm", false), ("Open danger confirm", false)] {
        let mut h = host_at(&port, 1280.0, 800.0, false, 1.0);
        open(&mut h, "dialog");
        h.app.focus = Focus::Tree;
        h.record();
        tap(&mut h, opener);
        h.app.focus = Focus::Tree; // the list had the keys when the mouse opened the dialog
        h.record();
        assert!(h.app.demo_uses_esc(), "{opener} is open");
        // typing goes to the dialog, not to the list's search
        text(&mut h, "z");
        assert!(h.app.demo_uses_esc(), "{opener} still open after a letter");
        assert_eq!(h.app.tree.pick.filter(), "", "the list's search did not take the letter");
        h.key(UiKey::Esc, Mods::NONE);
        h.record();
        assert!(!h.app.demo_uses_esc(), "Esc closed {opener}");
        assert_eq!(h.app.tree.pick.filter(), "", "the list behind did not react to the keys");
        // Enter on the notice closes it as well
        if enter_closes {
            tap(&mut h, opener);
            h.app.focus = Focus::Tree;
            h.record();
            h.key(UiKey::Enter, Mods::NONE);
            h.record();
            assert!(!h.app.demo_uses_esc(), "Enter closed {opener}");
        }
        h.app.focus = Focus::Tree;
        // with the dialog gone the list has the keys again: Esc leaves
        assert_eq!(h.key(UiKey::Esc, Mods::NONE), Flow::Back, "the next Esc goes back after {opener}");
    }
}

/// F-SDK-811: the Material variants of the page open with the entry transition, show their controls once it is over, answer from the keyboard and the
/// scrim as the variant says, and fade out after the answer, at five sizes and text 1x and 3x.
#[test]
fn the_material_variants_open_animate_answer_and_fade_out_at_five_sizes_and_text_1x_and_3x() {
    let port = MemReports::new();
    let variants = [("Alert", "OK"), ("Confirm", "Discard"), ("Destructive confirm", "Delete"), ("List choice", "USB headset"), ("Form dialog", "Save"), ("Full screen", "Save"), ("Strict (scrim ignored)", "Continue"), ("Long text", "Got it")];
    for (w, hgt, touch) in SIZES {
        for scale in SCALES {
            let mut h = host_at(&port, w, hgt, touch, scale);
            open_dialogs_state(&mut h, 0);
            let m = Metrics::new(w, hgt, 1.0, scale, touch);
            let mut t = 10_000;
            for (opener, control) in variants {
                if !has(&mut h, opener) {
                    continue; // a button of the row that does not fit the sample at this size
                }
                h.tick(t);
                tap(&mut h, opener);
                let first = h.record();
                assert!(h.app.demo_uses_esc(), "{opener} is open at {w}x{hgt} text {scale}");
                assert!(hits(&first).iter().all(|(_, x)| x.name == "Behind the dialog" || !x.name.is_empty()), "{opener}: only named controls");
                h.tick(t + 600);
                let l = h.record();
                let bad = problems(&l, &m);
                assert!(bad.is_empty(), "{opener} at {w}x{hgt} text {scale}: {bad:?}");
                assert!(hits(&l).iter().any(|(_, x)| x.name == control), "{opener} shows {control:?} at {w}x{hgt} text {scale}");
                // Esc answers it (the cancel, or the only button), then it fades out and is gone
                h.key(UiKey::Esc, Mods::NONE);
                h.record();
                assert!(!h.app.demo_uses_esc(), "{opener} closed");
                assert!(h.app.demo_note().contains("answered"), "{opener}: {}", h.app.demo_note());
                h.tick(t + 700);
                h.record();
                h.tick(t + 2000);
                h.record();
                t += 5000;
            }
        }
    }
}

#[test]
fn the_choice_variant_takes_the_arrows_and_enter_and_the_strict_one_ignores_the_scrim() {
    let port = MemReports::new();
    let mut h = host(&port);
    open_dialogs_state(&mut h, 0);
    h.tick(1000);
    tap(&mut h, "List choice");
    h.tick(2000);
    h.record();
    h.key(UiKey::Down, Mods::NONE);
    h.key(UiKey::Enter, Mods::NONE);
    h.record();
    assert!(h.app.demo_note().contains("choice:1"), "{}", h.app.demo_note());
    h.tick(4000);
    tap(&mut h, "Strict (scrim ignored)");
    h.tick(5000);
    tap(&mut h, "Behind the dialog");
    h.record();
    assert!(h.app.demo_uses_esc(), "a tap on the scrim of a strict dialog does nothing");
    h.key(UiKey::Esc, Mods::NONE);
    h.record();
    h.tick(7000);
    tap(&mut h, "Confirm");
    h.tick(8000);
    tap(&mut h, "Behind the dialog");
    h.record();
    assert!(!h.app.demo_uses_esc() && h.app.demo_note().contains("cancel"), "the scrim cancels an ordinary dialog: {}", h.app.demo_note());
}

fn golden(name: &str, text: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    match std::fs::read_to_string(&path) {
        Ok(old) if std::env::var("IYAKKI_BLESS").is_err() => assert_eq!(old, text, "{name} changed: read the difference, then IYAKKI_BLESS=1 to keep it"),
        _ => {
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder is made");
            std::fs::write(&path, text).expect("the golden file is written");
            eprintln!("golden written: {name}");
        }
    }
}

/// Golden pictures of the Dialogs page with a Material variant open (the display list as text, at three sizes).
#[test]
fn golden_pictures_of_the_dialogs_page_with_the_material_variants_open() {
    let port = MemReports::new();
    for (slug, opener) in [("page", ""), ("alert", "Alert"), ("destructive", "Destructive confirm"), ("choice", "List choice"), ("fullscreen", "Full screen")] {
        for (w, hgt, touch) in [(360.0, 740.0, true), (1280.0, 800.0, false), (1920.0, 1080.0, false)] {
            let mut h = host_at(&port, w, hgt, touch, 1.0);
            open_dialogs_state(&mut h, 0);
            if !opener.is_empty() {
                h.tick(1000);
                tap(&mut h, opener);
                h.tick(3000);
            }
            golden(&format!("dialogs-{slug}-{}x{}.txt", w as u32, hgt as u32), &h.record().to_text());
        }
    }
}

fn level_of(l: &DisplayList, name: &str) -> f32 {
    let v = hits(l).into_iter().find(|(_, h)| h.name == name).map(|(_, h)| h.value).unwrap_or_else(|| panic!("no {name}"));
    v.trim_start_matches("effects ").trim_end_matches('%').parse::<f32>().unwrap() / 100.0
}

fn move_to(h: &mut Host<WidgetsApp>, name: &str, t: u64) {
    let (x, y) = centre(&h.record(), name);
    h.mouse(x, y, Phase::Move, t);
    h.tick(t);
}

#[test]
fn the_effects_sheet_shows_the_three_skins_and_the_futuristic_hover_eases_in_over_the_clock_while_the_classic_one_never_lights() {
    let port = MemReports::new();
    // this test is about the skins' own easing: the host keeps the motion the person has by default
    let mut h = host(&port);
    h.look.motion = iyakki_ui_sdk::look::Motion::Full;
    open_dialogs_state(&mut h, 3);
    assert_eq!(h.app.state_name(), "Effects sheet");
    let l = h.record();
    for skin in ["classic", "futuristic", "from text"] {
        for what in ["Main button", "Button", "Card", "Selected row", "Selected tab", "level display"] {
            assert!(hits(&l).iter().any(|(_, x)| x.name == format!("{skin} skin, {what}")), "{skin} {what}");
        }
    }
    // how far the glows spread, all together: a hovered button spreads its glow wider
    let shadows = |l: &DisplayList| l.ops.iter().map(|o| if let Op::Shadow(_, _, spread, _) = o { *spread } else { 0.0 }).sum::<f32>();
    // the sheet's text is on the page, read by the same reader the skin uses
    assert!(l.texts().iter().any(|t| t.contains("bar { glow: 1; }")), "the CSS-like text is shown");
    let rest = shadows(&l);
    // the classic main button does not light
    let flat = |l: &DisplayList| l.ops.iter().filter(|o| matches!(o, Op::Gradient(..))).count();
    let before = (shadows(&l), flat(&l));
    move_to(&mut h, "classic skin, Main button", 5000);
    let l = h.record();
    assert_eq!(level_of(&l, "classic skin, Main button"), 1.0, "no easing in the classic skin: at once");
    assert_eq!((shadows(&l), flat(&l)), before, "and nothing lights");
    // the futuristic one eases in over the host's time: 0 at once, in between, then 1
    move_to(&mut h, "futuristic skin, Main button", 6000);
    h.tick(6000);
    let first = level_of(&h.record(), "futuristic skin, Main button");
    assert_eq!(first, 0.0, "starts from rest");
    h.tick(6060);
    let mid = level_of(&h.record(), "futuristic skin, Main button");
    assert!(mid > 0.1 && mid < 0.9, "{mid}");
    h.tick(6300);
    let l = h.record();
    assert_eq!(level_of(&l, "futuristic skin, Main button"), 1.0);
    assert!(shadows(&l) > rest, "the hovered button glows");
}

#[test]
fn with_reduced_motion_the_hover_look_comes_at_once() {
    let port = MemReports::new();
    let mut look = Look::default();
    look.motion = iyakki_ui_sdk::look::Motion::Reduced;
    let mut h = Host::new(WidgetsApp::new(Box::new(port.clone())), look, Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.resize(1280.0, 720.0);
    h.tick(1);
    open_dialogs_state(&mut h, 3);
    move_to(&mut h, "futuristic skin, Main button", 7000);
    h.tick(7001);
    assert_eq!(level_of(&h.record(), "futuristic skin, Main button"), 1.0);
}

#[test]
fn the_effects_sheet_stays_inside_the_pane_and_names_every_control_at_five_sizes_and_text_1x_and_3x() {
    let port = MemReports::new();
    for (w, hgt, touch) in SIZES {
        for scale in SCALES {
            let mut h = host_at(&port, w, hgt, touch, scale);
            open_dialogs_state(&mut h, 3);
            let l = h.record();
            let bad = problems(&l, &Metrics::new(w, hgt, 1.0, scale, touch));
            assert!(bad.is_empty(), "{w}x{hgt} text {scale}: {bad:?}");
        }
    }
}

#[test]
fn the_skin_chooser_offers_the_four_material_flavours_and_each_draws_the_sample_with_its_own_accent() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let port = MemReports::new();
    let mut h = host(&port);
    open_dialogs_state(&mut h, 0);
    tap(&mut h, "Save / Cancel");
    assert_eq!(super::SKIN_NAMES.len(), 4 + MATERIAL_FLAVOURS.len(), "the host, three chromes and the flavours");
    let mut seen = Vec::new();
    for (i, key) in MATERIAL_FLAVOURS.iter().enumerate() {
        h.app.skin = super::FIRST_FLAVOUR + i;
        let l = h.record();
        let accent = shipped().into_iter().find(|(k, _)| k == key).unwrap().1.unwrap().look.theme.accent;
        let filled = l.ops.iter().filter(|o| matches!(o, Op::RoundRect(_, _, c) if *c == accent)).count();
        assert!(filled > 0, "{key}: the main button is filled with the flavour's accent");
        assert!(!seen.contains(&accent), "{key}: its own accent");
        seen.push(accent);
    }
}

// ---- F-SDK-3904 and F-SDK-3903 in the bench: a link in a rich dialog body, and the weight of the icons

#[test]
fn the_rich_body_dialog_keeps_a_pressed_link_for_the_app_says_so_and_opens_nothing() {
    let port = MemReports::new();
    for (w, hgt, touch) in [(1000.0, 900.0, false), (1280.0, 900.0, false), (1600.0, 900.0, false)] {
        let mut h = host_at(&port, w, hgt, touch, 1.0);
        open_dialogs_state(&mut h, 0);
        tap(&mut h, "Rich body with a link");
        let said = h.record().texts().join(" ");
        assert!(said.contains("Read the guide"), "{w}x{hgt}: {said}");
        tap(&mut h, "the guide");
        assert!(h.app.log_lines().iter().any(|l| l.contains("link https://example.org/guide kept for the app, not opened")), "{w}x{hgt}: {:?}", h.app.log_lines());
        assert!(h.record().texts().join(" ").contains("Read"), "the dialog stays open after the link");
        h.key(UiKey::Enter, Mods::NONE);
        assert!(h.app.log_lines().iter().any(|l| l.contains("rich body: answered \"ok\"")), "{:?}", h.app.log_lines());
    }
}

/// F-SDK-3904: with a port that opens addresses through the core, a pressed link asks (nothing opens), the card shows, and only the yes opens it.
#[test]
fn a_pressed_link_asks_the_core_shows_the_card_and_opens_the_address_only_after_the_yes() {
    let open = iyakki_ui_sdk::openaddress::MemOpenAddress::new();
    let port = MemReports::new().with_open_address(open.clone());
    let mut h = host_at(&port, 1280.0, 900.0, false, 1.0);
    open_dialogs_state(&mut h, 0);
    tap(&mut h, "Rich body with a link");
    tap(&mut h, "the guide");
    assert_eq!(open.asked(), [("widgets".to_string(), "https://example.org/guide".to_string())]);
    assert!(open.opened().is_empty(), "asking opens nothing");
    let said = h.record().texts().join(" ");
    assert!(said.contains("Open this address?") && said.contains("https://example.org/guide"), "{said}");
    tap(&mut h, "Open");
    assert_eq!(open.opened(), ["https://example.org/guide"]);
    assert!(h.record().texts().join(" ").contains("Opened https://example.org/guide"), "the status says so");
}

#[test]
fn a_no_on_the_link_card_opens_nothing_and_answers_no_to_the_core() {
    let open = iyakki_ui_sdk::openaddress::MemOpenAddress::new();
    let port = MemReports::new().with_open_address(open.clone());
    let mut h = host_at(&port, 1280.0, 900.0, false, 1.0);
    open_dialogs_state(&mut h, 0);
    tap(&mut h, "Rich body with a link");
    tap(&mut h, "the guide");
    tap(&mut h, "Cancel");
    assert!(open.opened().is_empty());
    assert_eq!(open.answers(), [("m1".to_string(), false)]);
}

#[test]
fn the_icons_page_draws_with_the_stroke_of_the_skin_so_the_futuristic_chrome_is_lighter_than_the_classic() {
    use iyakki_ui_sdk::look::{Chrome, Look};
    let strokes = |chrome: Chrome| {
        let port = MemReports::new();
        let look = iyakki_ui_sdk::skin::compose(&Look::default(), &Look::default().theme, chrome);
        let mut h = Host::new(WidgetsApp::new(Box::new(port)), look, Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        h.resize(1280.0, 720.0);
        h.tick(1);
        open(&mut h, "icons");
        let l = h.record();
        l.ops.iter().filter_map(|o| if let Op::Path { stroke: Some((_, w)), .. } = o { Some(*w) } else { None }).fold(0.0f32, f32::max)
    };
    assert!(strokes(Chrome::Futuristic) < strokes(Chrome::Classic), "the lighter skin draws thinner icon strokes");
}
