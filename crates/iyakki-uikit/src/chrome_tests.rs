//! The Material chrome painter (F-SDK-815, F-SDK-816): the pixels of the bar, the dock plate, a dialog and its buttons in every flavour, AA for every
//! ink on every ground it is drawn on, and the old look untouched.
use super::*;
use crate::fx;
use crate::gfx::rgb;
use crate::look::Look;
use crate::skins::MATERIAL_FLAVOURS;
use crate::ui::{DIM, ERR, MUTED, TEXT};

fn px(g: &Gfx, x: f32, y: f32) -> [u8; 4] {
    let i = ((y as u32 * g.width() + x as u32) * 4) as usize;
    let d = g.rgba();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

pub(crate) fn flavour_look(key: &str) -> Look {
    crate::skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is not shipped")).1.unwrap().look
}

/// A flavour chosen for the thread, put back when dropped (the theme, the custom colours and the active Look are per thread).
pub(crate) struct Chosen(pub Theme);

impl Chosen {
    pub(crate) fn new(key: &str) -> Chosen {
        let look = flavour_look(key);
        let t = crate::usertheme::leak(&crate::usertheme::UserTheme { name: look.name.clone(), theme: look.theme }).expect("room for a theme");
        theme::set_custom(Some(t));
        crate::look_registry::set_active(&look);
        Chosen(*t)
    }
}

impl Drop for Chosen {
    fn drop(&mut self) {
        theme::set_custom(None);
        theme::set_current(theme::ThemeId::Dark);
        crate::look_registry::set_active(&Look::default());
    }
}

fn close(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= 2)
}

#[test]
fn the_painter_is_off_until_a_material_flavour_is_chosen() {
    assert!(!on());
    for k in MATERIAL_FLAVOURS {
        let _c = Chosen::new(k);
        assert!(on(), "{k}");
    }
    assert!(!on(), "put back when the flavour is let go");
    crate::look_registry::set_active(&flavour_look("paper"));
    assert!(!on(), "another skin is not Material");
    crate::look_registry::set_active(&Look::default());
}

#[test]
fn the_top_bar_is_the_flavours_container_with_one_rule_and_a_shadow_in_every_flavour() {
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let mut g = Gfx::new(400, 120);
        theme::with_raw(|| g.clear(c.0.bg_top));
        top_bar(&mut g, 400.0, 48.0, 1.0);
        assert!(close(px(&g, 200.0, 20.0), c.0.panel), "{k}: the bar is the panel container, got {:?}", px(&g, 200.0, 20.0));
        assert_ne!(px(&g, 200.0, 47.0), c.0.panel, "{k}: a rule closes the bar");
        assert_ne!(px(&g, 200.0, 49.0), c.0.bg_top, "{k}: the shadow falls under the bar");
        assert_eq!(px(&g, 200.0, 90.0), c.0.bg_top, "{k}: only a soft shadow, nothing further down");
    }
}

#[test]
fn the_dock_plate_is_the_card_container_with_rounded_corners_and_a_shadow() {
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let mut g = Gfx::new(300, 200);
        theme::with_raw(|| g.clear(c.0.bg_top));
        plate(&mut g, R::new(40.0, 40.0, 220.0, 100.0), 22.0, 1.0);
        assert!(close(px(&g, 150.0, 90.0), c.0.card), "{k}: plate {:?}", px(&g, 150.0, 90.0));
        assert_ne!(px(&g, 41.0, 41.0), c.0.card, "{k}: the corner is rounded");
        assert_ne!(px(&g, 150.0, 146.0), c.0.bg_top, "{k}: elevation 2 throws a shadow below");
    }
}

fn frame(w: u32, h: u32) -> (Gfx, R) {
    let mut g = Gfx::new(w, h);
    g.clear(rgb(40, 40, 40));
    (g, R::new(0.0, 0.0, w as f32, h as f32))
}

#[test]
fn a_confirm_dialog_is_a_large_rounded_raised_surface_over_a_scrim_with_a_filled_main_button_and_a_text_cancel() {
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let (mut g, area) = frame(800, 400);
        let base = px(&g, 5.0, 5.0);
        crate::widgets::render_confirm(&mut g, area, 1.0, "Delete this file?", "Delete");
        let scrimmed = px(&g, 5.0, 5.0);
        assert!(scrimmed[0] < base[0] && scrimmed[1] < base[1], "{k}: the page is dimmed by the scrim, {base:?} -> {scrimmed:?}");
        let panel = fx::modal_rect_for_test(area, 1.0, 540.0, 170.0);
        let inside = px(&g, panel.x + 10.0, panel.y + panel.h / 2.0);
        assert!(close(inside, c.0.card), "{k}: the dialog is the card container, got {inside:?}");
        assert_ne!(px(&g, panel.x + 1.0, panel.y + 1.0), c.0.card, "{k}: the 28 px corner is round");
        // the main button is a filled pill in the error colour (a destructive confirm); Cancel has no face
        let by = panel.y + panel.h - 58.0 + 14.0 * 2.1 / 2.0;
        let yes = px(&g, panel.x + 24.0 + 4.0, by);
        assert!(close(yes, c.0.err), "{k}: the destructive confirm is filled in the error colour, got {yes:?}");
        let cancel = px(&g, panel.x + 24.0 + 150.0 + 4.0, by);
        assert!(close(cancel, c.0.card), "{k}: Cancel is a text button with no face, got {cancel:?}");
    }
}

#[test]
fn the_buttons_have_four_weights_and_a_label_that_reads_on_each() {
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let t = &c.0;
        for (w, face) in [(Weight::Filled, t.accent), (Weight::Danger, t.err), (Weight::Tonal, t.button)] {
            let mut g = Gfx::new(120, 60);
            theme::with_raw(|| g.clear(t.card));
            let tok = button(&mut g, R::new(10.0, 10.0, 100.0, 40.0), 1.0, w, false, true);
            assert!(close(px(&g, 60.0, 30.0), face), "{k} {w:?}: face {:?}", px(&g, 60.0, 30.0));
            let label = resolved(tok);
            assert!(fx::contrast(label, face) >= 4.5, "{k} {w:?}: the label {label:?} on {face:?} is {:.2}:1", fx::contrast(label, face));
        }
        let mut g = Gfx::new(120, 60);
        theme::with_raw(|| g.clear(t.card));
        let tok = button(&mut g, R::new(10.0, 10.0, 100.0, 40.0), 1.0, Weight::Text, false, true);
        assert!(close(px(&g, 60.0, 30.0), t.card), "{k}: a text button has no face");
        assert!(fx::contrast(resolved(tok), t.card) >= 4.5, "{k}: the text button's label is {:.2}:1 on the card", fx::contrast(resolved(tok), t.card));
        button(&mut g, R::new(10.0, 10.0, 100.0, 40.0), 1.0, Weight::Text, true, true);
        assert_ne!(px(&g, 60.0, 30.0), t.card, "{k}: the pointer lights a state layer");
    }
}

/// Every ink the chrome draws, on every ground it draws it on, at WCAG AA (4.5:1 for text, 3:1 for the dim step), in all four flavours.
#[test]
fn every_text_and_ground_pair_of_the_chrome_reads_at_aa_in_every_flavour() {
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let t = &c.0;
        let grounds = [("top bar", t.panel), ("hover on the bar", t.card_hover), ("card, dock plate, dialog", t.card), ("selected tile", t.card_sel), ("tonal button", t.button), ("page", t.bg_top), ("field", t.field)];
        for (what, ground) in grounds {
            for (name, ink, min) in [("text", theme::themed(TEXT), 4.5), ("muted", theme::themed(MUTED), 4.5), ("dim", theme::themed(DIM), 3.0)] {
                if name == "dim" && ground == t.button {
                    continue; // the dim step is not drawn on a tonal button
                }
                let r = fx::contrast(ink, ground);
                assert!(r >= min, "{k}: {name} {ink:?} on {what} {ground:?} is {r:.2}:1, needs {min}:1");
            }
        }
        for (what, ink, ground) in [("error text on the card", theme::themed(ERR), t.card), ("accent on the card", t.accent, t.card)] {
            let r = fx::contrast(ink, ground);
            assert!(r >= 3.0, "{k}: {what} is {r:.2}:1");
        }
    }
}

/// The old look must be byte for byte what it was: the shapes drawn by the shared helpers hash to the value taken before the Material painter existed.
#[test]
fn the_default_look_draws_exactly_as_before() {
    assert!(!on());
    let mut g = Gfx::new(420, 260);
    g.clear(rgb(14, 16, 28));
    let a = [70, 225, 255, 255];
    fx::card(&mut g, R::new(10.0, 10.0, 120.0, 60.0), 1.0, a, 0.0);
    fx::panel(&mut g, R::new(140.0, 10.0, 100.0, 60.0), 1.0, a);
    fx::well(&mut g, R::new(250.0, 10.0, 80.0, 60.0), 1.0);
    fx::tile(&mut g, R::new(10.0, 90.0, 100.0, 80.0), 1.0, a, true, false, true);
    fx::row_at(&mut g, 120.0, 90.0, 100.0, 30.0, 12.0, true, false, a);
    fx::glass(&mut g, 120.0, 130.0, 100.0, 30.0, 12.0, a);
    fx::pill(&mut g, R::new(230.0, 90.0, 90.0, 30.0), 1.0, a, false, true);
    fx::pill(&mut g, R::new(330.0, 90.0, 80.0, 30.0), 1.0, ERR, true, true);
    fx::chrome_button(&mut g, R::new(230.0, 130.0, 28.0, 28.0), 1.0, true, a);
    fx::field_frame(&mut g, R::new(270.0, 130.0, 120.0, 34.0), 1.0, true, a);
    crate::widgets::render_confirm(&mut g, R::new(0.0, 180.0, 420.0, 80.0), 1.0, "", "");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in g.rgba() {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    assert_eq!(h, GOLDEN_DEFAULT, "the default look changed: {h:#x}");
}

/// Taken with the Material painter switched off (the old drawing alone).
const GOLDEN_DEFAULT: u64 = 0xcd96_380f_9ab8_cc6a;

#[test]
fn the_flavours_draw_the_same_shapes_and_differ_in_colour() {
    let mut seen = Vec::new();
    for k in MATERIAL_FLAVOURS {
        let _c = Chosen::new(k);
        let mut g = Gfx::new(300, 200);
        g.clear(rgb(40, 40, 40));
        fx::card(&mut g, R::new(10.0, 10.0, 120.0, 60.0), 1.0, [70, 225, 255, 255], 0.0);
        fx::pill(&mut g, R::new(150.0, 20.0, 90.0, 30.0), 1.0, [70, 225, 255, 255], false, true);
        seen.push(g.rgba().to_vec());
    }
    for i in 1..seen.len() {
        assert_ne!(seen[0], seen[i], "the flavours differ in colour");
    }
}

/// The danger button ("Power off" of the power menu) is red, not grey: in the Light theme with the old chrome the face is tinted with the error colour
/// and the outline is the error colour; in every Material flavour the face is the flavour's error colour.
#[test]
fn the_danger_button_is_red_in_the_light_theme_and_in_every_flavour() {
    let draw = |bg: [u8; 4]| {
        let mut g = Gfx::new(200, 60);
        theme::with_raw(|| g.clear(bg));
        g.button(10.0, 10.0, 15.0, "Power off", ERR, crate::ui::Event::Tick);
        g
    };
    let redder = |p: [u8; 4], by: i32| i32::from(p[0]) - i32::from(p[1]) >= by && i32::from(p[0]) - i32::from(p[2]) >= by;
    theme::set_current(theme::ThemeId::Light);
    let g = draw(theme::themed(crate::ui::CARD));
    theme::set_current(theme::ThemeId::Dark);
    assert!(redder(px(&g, 18.0, 26.0), 10), "the face of Power off is not tinted red in the Light theme: {:?}", px(&g, 18.0, 26.0));
    assert!(redder(px(&g, 60.0, 10.0), 60), "the outline of Power off is not red in the Light theme: {:?}", px(&g, 60.0, 10.0));
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let g = draw(c.0.card);
        assert!(redder(px(&g, 18.0, 26.0), 40), "{k}: the face of Power off is not red: {:?}", px(&g, 18.0, 26.0));
    }
}

/// The chips of the sign-in bar and the tenant strip, and the keyboard's floating button, in every flavour: round, the right container, a state layer
/// under the pointer, and the label (the text token) reads at AA on every one of them.
#[test]
fn the_chips_and_the_floating_button_are_material_in_every_flavour_and_their_label_reads() {
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let t = &c.0;
        let r = R::new(20.0, 20.0, 120.0, 30.0);
        let draw = |kind: ChipKind, hot: bool| {
            let mut g = Gfx::new(200, 80);
            theme::with_raw(|| g.clear(t.panel));
            chip(&mut g, r, 1.0, kind, hot);
            g
        };
        let mid = (80.0, 35.0);
        let sel = draw(ChipKind::Selected, false);
        assert!(close(px(&sel, mid.0, mid.1), t.card_sel), "{k}: the chosen chip is the secondary container, got {:?}", px(&sel, mid.0, mid.1));
        assert_eq!(px(&sel, 21.0, 21.0), t.panel, "{k}: the corner is round");
        let plain = draw(ChipKind::Plain, false);
        assert!(close(px(&plain, mid.0, mid.1), t.panel), "{k}: a plain chip has no fill");
        assert_ne!(px(&plain, 80.0, 20.0), t.panel, "{k}: a plain chip is outlined");
        let lit = draw(ChipKind::Plain, true);
        assert_ne!(px(&lit, mid.0, mid.1), t.panel, "{k}: the pointer lights the state layer");
        let danger = draw(ChipKind::Danger, false);
        // the outline is one pixel wide and not on a whole pixel: the nearest of the pixels across its edge is nearer the error colour than the page
        let dist = |a: [u8; 4], b: [u8; 4]| (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).abs()).sum::<i32>();
        let edge = [px(&danger, 80.0, 19.0), px(&danger, 80.0, 20.0)].into_iter().min_by_key(|p| dist(*p, t.err)).unwrap();
        assert!(dist(edge, t.err) < dist(edge, t.panel), "{k}: a danger chip has the error outline, got {edge:?}");
        for (name, g) in [("selected", &sel), ("plain", &plain), ("plain hot", &lit), ("danger", &danger), ("danger hot", &draw(ChipKind::Danger, true)), ("selected hot", &draw(ChipKind::Selected, true))] {
            let ground = px(g, mid.0, mid.1);
            let label = resolved(crate::ui::TEXT);
            assert!(fx::contrast(label, ground) >= 4.5, "{k} {name}: the label {label:?} on {ground:?} is {:.2}:1", fx::contrast(label, ground));
        }
        // the floating button: the tonal container with a shadow, round-cornered, a state layer under the pointer
        let mut g = Gfx::new(120, 120);
        theme::with_raw(|| g.clear(t.bg_top));
        fab(&mut g, R::new(30.0, 30.0, 48.0, 48.0), 1.0, false);
        assert!(close(px(&g, 54.0, 54.0), t.button), "{k}: the floating button is the tonal container, got {:?}", px(&g, 54.0, 54.0));
        assert_ne!(px(&g, 54.0, 84.0), t.bg_top, "{k}: elevation 3 throws a shadow below");
        assert_ne!(px(&g, 31.0, 31.0), t.button, "{k}: the corner is rounded");
        let mut h = Gfx::new(120, 120);
        theme::with_raw(|| h.clear(t.bg_top));
        fab(&mut h, R::new(30.0, 30.0, 48.0, 48.0), 1.0, true);
        assert_ne!(px(&h, 54.0, 54.0), px(&g, 54.0, 54.0), "{k}: the pointer lights the state layer");
        assert!(fx::contrast(resolved(crate::ui::TEXT), px(&g, 54.0, 54.0)) >= 4.5, "{k}: the keys of the keyboard glyph read on the button");
    }
}

/// A panel a screen draws itself (a popover, a card, a consent body) goes through `fx::own_panel`: the old fill exactly as before without the family, the
/// raised panel container (round, a shadow, a thin outline) in every flavour.
#[test]
fn a_panel_a_screen_draws_itself_is_the_old_fill_by_default_and_the_raised_container_in_every_flavour() {
    let old = rgb(16, 21, 40);
    let r = R::new(30.0, 30.0, 140.0, 80.0);
    let mut g = Gfx::new(200, 160);
    g.clear(rgb(40, 40, 40));
    fx::own_panel(&mut g, r, 10.0, 1.0, old);
    let mut want = Gfx::new(200, 160);
    want.clear(rgb(40, 40, 40));
    want.rrect(r.x, r.y, r.w, r.h, 10.0, old);
    assert_eq!(g.rgba(), want.rgba(), "no flavour chosen: the screen's own fill, nothing else");
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        let mut g = Gfx::new(200, 160);
        theme::with_raw(|| g.clear(c.0.bg_top));
        fx::own_panel(&mut g, r, 10.0, 1.0, old);
        assert!(close(px(&g, 100.0, 70.0), c.0.panel), "{k}: the panel container, got {:?}", px(&g, 100.0, 70.0));
        assert_ne!(px(&g, 100.0, 114.0), c.0.bg_top, "{k}: a soft shadow under it");
        assert_ne!(px(&g, 31.0, 31.0), c.0.panel, "{k}: the corner is round");
        assert!(fx::contrast(resolved(crate::ui::TEXT), px(&g, 100.0, 70.0)) >= 4.5, "{k}: text reads on it");
    }
}

/// F-SDK-3901 (lane M1): the cyan extras of the top bar (Home, volume, Settings) take the Material family: the flavour's accent in a Material flavour, the
/// cyan of the language everywhere else. Written before `fx::bar_accent`.
#[test]
fn the_cyan_extras_of_the_bar_are_the_flavours_accent_in_material_and_cyan_everywhere_else() {
    assert_eq!(fx::bar_accent(), fx::CYAN, "no flavour: the cyan of the language, exactly as before");
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        assert_eq!(resolved(fx::bar_accent()), c.0.accent, "{k}: the flavour's accent");
        assert!(fx::contrast(resolved(fx::bar_accent()), c.0.panel) >= 3.0, "{k}: a bar icon in it reads on the panel");
    }
    assert_eq!(fx::bar_accent(), fx::CYAN, "put back");
}

/// F-SDK-8201 (lane test-sdk3, 2026-12-04): the named legacy inks that were mapped onto palette tokens really follow the theme when `Gfx` draws
/// them: Dark draws the bytes of the token, Light draws something else, and no Material flavour leaves the ground, plate and text unreadable.
/// The inks that were kept as literals (dark ink on a chip, the alert strip) are drawn as written in Dark. Why: only the mapping
/// of the code was proven, never that the picture follows. To remove: delete this test with `legacy_ink`.
#[test]
fn the_legacy_inks_on_tokens_follow_the_light_theme_and_the_flavours() {
    use crate::legacy_ink as li;
    let mapped = [
        ("PLATE", li::PLATE),
        ("PLATE_HOT", li::PLATE_HOT),
        ("TRACK", li::TRACK),
        ("FRAME_BLUE", li::FRAME_BLUE),
        ("MUTE_BLUE", li::MUTE_BLUE),
        ("MUTE_GREY", li::MUTE_GREY),
        ("LINK_TEXT", li::LINK_TEXT),
        ("ASSIST_GROUND", li::ASSIST_GROUND),
    ];
    let kept = [("INK_ON_CHIP", li::INK_ON_CHIP), ("ALERT_STRIP", li::ALERT_STRIP), ("WARN_PLATE", li::WARN_PLATE), ("NOTE_GROUND", li::NOTE_GROUND)];
    let draw = |ink: [u8; 4]| {
        let mut g = Gfx::new(20, 20);
        g.rect(0.0, 0.0, 20.0, 20.0, ink);
        px(&g, 10.0, 10.0)
    };
    theme::set_current(theme::ThemeId::Dark);
    for (n, ink) in mapped.iter().chain(kept.iter()) {
        assert_eq!(draw(*ink), *ink, "{n}: Dark draws the ink as written");
    }
    theme::set_current(theme::ThemeId::Light);
    for (n, ink) in &mapped {
        assert_ne!(draw(*ink), *ink, "{n}: Light draws a different colour, the tile follows the light theme");
    }
    theme::set_current(theme::ThemeId::Dark);
    for k in MATERIAL_FLAVOURS {
        let c = Chosen::new(k);
        assert!(close(draw(li::PLATE), c.0.card) || draw(li::PLATE) != li::PLATE, "{k}: the plate is the flavour's, not the Dark navy");
        assert!(fx::contrast(draw(li::LINK_TEXT), draw(li::LINK_GROUND)) >= 3.0, "{k}: the link card's text reads on its ground");
    }
}
