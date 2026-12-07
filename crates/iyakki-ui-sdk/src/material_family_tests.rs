//! F-SDK-817: the Material family is a skin family. A flavour (light, dark, green, gold) is a shipped Look file: colours and `chrome = material`, nothing
//! else; the widgets read the family through the skin tokens (shape, elevation, button and field style, state rules), with no branch on the family in
//! any widget. Checked here: the flavours are data and pass the contrast rules, the family draws the same shapes in every flavour and only the colours
//! change, the default skin is untouched, and a picture of each core widget in the light and the dark flavour is a golden file.

use crate::canvas::{Canvas, TextStyle};
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::{Chrome, Look};
use crate::modal::Dialog;
use crate::modalform::ModalForm;
use crate::size::{Metrics, TypeRole};
use crate::skin::{self, ButtonStyle, FieldStyle, Skin};
use crate::skins::{self, MATERIAL_FLAVOURS};
use crate::tokens::{Radius, Space, Tokens};
use iyakki_uikit::usertheme::contrast;
use crate::widgets::{self, ButtonSpec, ButtonVariant};

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

fn metrics_of(look: &Look, w: f32, h: f32) -> Metrics {
    Metrics::new(w, h, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look))
}

/// The core widgets in a column: the three buttons of the family, a danger button, a text box empty and with the keyboard, a card, a selected row.
fn scene(c: &mut dyn Canvas, look: &Look, m: &Metrics, area: Rect) {
    let th = &look.theme;
    c.gradient(area, th.bg_top, th.bg_bottom);
    let (g, h) = (m.gap(Space::Md), m.control_h());
    let mut y = area.y + g;
    let w = area.w - 2.0 * g;
    let third = (w - 2.0 * g) / 3.0;
    widgets::button(c, th, m, Rect::new(g, y, third, h), "Cancel", 1, false);
    widgets::button_with(c, th, m, Rect::new(g + third + g, y, third, h), &ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new("Later", 2, false) });
    widgets::button(c, th, m, Rect::new(g + 2.0 * (third + g), y, third, h), "Save", 3, true);
    y += h + g;
    widgets::button_with(c, th, m, Rect::new(g, y, third, h), &ButtonSpec { danger: true, ..ButtonSpec::new("Delete", 4, false) });
    widgets::button_with(c, th, m, Rect::new(g + third + g, y, third, h), &ButtonSpec { enabled: false, ..ButtonSpec::new("Off", 5, true) });
    y += h + g;
    widgets::field(c, th, m, Rect::new(g, y, w, h), "Name", "", false, 6);
    y += h + g;
    widgets::field(c, th, m, Rect::new(g, y, w, h), "Name", "Anna", true, 7);
    y += h + g;
    widgets::surface(c, th, m, Rect::new(g, y, w, 2.0 * h), th.card, Radius::Md, true);
    c.text(2.0 * g, y + g, m.size(TypeRole::Body), th.text, "A card", TextStyle::Regular);
    y += 2.0 * h + g;
    widgets::row(c, th, m, Rect::new(g, y, w, h), "A selected row", true, 8);
    y += h + g;
    widgets::row(c, th, m, Rect::new(g, y, w, h), "A row", false, 9);
}

fn picture(look: &Look, what: &dyn Fn(&mut dyn Canvas, &Look, &Metrics, Rect)) -> DisplayList {
    let (w, h) = (420.0, 520.0);
    let m = metrics_of(look, w, h);
    let mut c = ListCanvas::new(w, h);
    what(&mut c, look, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn dialog_picture(look: &Look) -> DisplayList {
    picture(look, &|c, l, m, a| {
        scene(c, l, m, a);
        Dialog::ask(40, "Delete the share?", "Other computers lose it at once. Your files stay.", "Delete", true).draw(c, &l.theme, m, a)
    })
}

fn form_picture(look: &Look) -> DisplayList {
    picture(look, &|c, l, m, a| {
        scene(c, l, m, a);
        ModalForm::new(90, "Rename the share").with_note("Other computers see this name.").text("Name", "photos", "letters and digits").with_submit("Rename").draw(c, &l.theme, m, a)
    })
}

/// A golden file next to the crate's tests: written (and the test failed, to be read) when missing; compared exactly otherwise.
pub(crate) fn golden(name: &str, got: &DisplayList) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/material").join(format!("{name}.txt"));
    let text = got.to_text();
    match std::fs::read_to_string(&path) {
        Ok(want) => assert_eq!(want, text, "{name}: the picture changed; read the difference, then delete {} to write it again", path.display()),
        Err(_) => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &text).unwrap();
            panic!("{name}: no golden file; wrote {}, read it and run again", path.display());
        }
    }
}

/// What a picture draws with the colours taken out: the kinds of marks, their rectangles and radii, the texts.
fn structure(d: &DisplayList) -> Vec<String> {
    d.ops
        .iter()
        .map(|o| match o {
            Op::Rect(r, _) => format!("rect {r:?}"),
            Op::RoundRect(r, rad, _) => format!("rrect {r:?} {rad}"),
            Op::Outline(r, rad, w, _) => format!("outline {r:?} {rad} {w}"),
            Op::Gradient(r, _, _) => format!("gradient {r:?}"),
            Op::Shadow(r, rad, s, _) => format!("shadow {r:?} {rad} {s}"),
            Op::Text { x, y, size, text, .. } => format!("text {x} {y} {size} {text}"),
            Op::Hit(r, h) => format!("hit {r:?} {} {}", h.action, h.name),
            other => format!("{:?}", std::mem::discriminant(other)),
        })
        .collect()
}

#[test]
fn every_flavour_is_a_shipped_data_file_of_the_material_chrome_that_differs_only_in_colour() {
    assert_eq!(MATERIAL_FLAVOURS.len(), 4, "light, dark, green and gold");
    let first = flavour(MATERIAL_FLAVOURS[0]);
    for key in MATERIAL_FLAVOURS {
        let l = flavour(key);
        assert_eq!(l.surface.chrome, Chrome::Material, "{key}");
        assert_eq!(l.surface, first.surface, "{key}: a flavour changes colours only, not shape, edge, elevation or chrome");
        assert_eq!(Skin::of(&l), Skin::material(), "{key}: the skin is the family's");
        assert_eq!(Look::from_text(&l.to_text()).unwrap(), l, "{key}: reads back from its own text");
    }
    let names: Vec<_> = MATERIAL_FLAVOURS.iter().map(|k| flavour(k).theme.accent).collect();
    for (i, a) in names.iter().enumerate() {
        assert!(names.iter().skip(i + 1).all(|b| a != b), "each flavour has its own accent");
    }
}

#[test]
fn every_flavour_passes_the_contrast_rules_text_on_every_ground_the_accent_and_the_label_on_it() {
    for key in MATERIAL_FLAVOURS {
        let t = flavour(key).theme;
        assert!(skin::check_theme(&t).is_ok(), "{key}: {:?}", skin::check_theme(&t));
        for (name, g) in [("page", t.bg_top), ("page bottom", t.bg_bottom), ("card", t.card), ("card selected", t.card_sel), ("panel", t.panel), ("field", t.field), ("well", t.well), ("button", t.button)] {
            for (tn, ink) in [("text", t.text), ("muted", t.muted)] {
                let r = contrast(ink, g);
                assert!(r >= 4.5, "{key}: {tn} on {name} is {r:.2}:1");
            }
            assert!(contrast(t.dim, g) >= 3.0, "{key}: dim on {name}");
        }
        for (name, g) in [("card", t.card), ("page", t.bg_top), ("panel", t.panel)] {
            assert!(contrast(t.accent, g) >= 3.0, "{key}: accent on {name}");
        }
        assert!(contrast(skins::label_on(&t, t.accent), t.accent) >= 4.5, "{key}: the label on the accent");
        assert!(contrast(skins::label_on(&t, t.err), t.err) >= 4.5, "{key}: the label on the danger colour");
        // the text on a hovered or pressed main button (the state layer) still reads
        for shade in [8, 12] {
            let lit = crate::effects::Tone::shaded(crate::effects::Base::Accent, shade).resolve(&t, t.accent);
            assert!(contrast(skins::label_on(&t, lit), lit) >= 4.5, "{key}: label on the accent with the state layer {shade}");
        }
    }
}

#[test]
fn the_family_is_skin_tokens_text_buttons_pill_main_button_filled_boxes_and_it_survives_the_skin_text() {
    let s = Skin::material();
    assert_eq!((s.button, s.primary, s.field), (ButtonStyle::Text, ButtonStyle::Pill, FieldStyle::Filled));
    assert!(s.animate, "state changes ease");
    let back = Skin::from_text(&s.to_text()).unwrap();
    assert_eq!(back, s, "a skin file can say all of it");
    let edited = Skin::from_text("base = material\nfield = outlined\nbutton = tonal").unwrap();
    assert_eq!((edited.field, edited.button), (FieldStyle::Outlined, ButtonStyle::Tonal));
    assert!(Skin::from_text("field = rounded").is_err());
    // the skin text names the family
    assert_eq!(Skin::from_text("base = material").unwrap(), s);
}

#[test]
fn the_default_skin_is_untouched_classic_with_outlined_boxes_and_solid_buttons() {
    let d = Skin::default();
    assert_eq!(d, Skin::classic());
    assert_eq!((d.chrome, d.field, d.button, d.primary), (Chrome::Classic, FieldStyle::Outlined, ButtonStyle::Solid, ButtonStyle::Solid));
    assert_eq!(Look::default().surface.chrome, Chrome::Classic, "Material is what a person picks; nothing changes until then");
    assert_eq!(Skin::of(&Look::default()), Skin::classic());
}

#[test]
fn a_text_button_has_no_face_the_main_button_is_pill_round_and_a_box_is_filled_with_a_rule_not_outlined() {
    let look = flavour("material-light");
    let dl = picture(&look, &scene);
    let th = look.theme;
    let m = metrics_of(&look, 420.0, 520.0);
    // the main button: a round-ended face in the accent colour
    let pill = dl.ops.iter().filter_map(|o| if let Op::RoundRect(r, rad, c) = o { (*c == th.accent).then_some((r.h, *rad)) } else { None }).next().expect("the main button is filled");
    assert!((pill.1 - pill.0 / 2.0).abs() < 0.5, "fully round ends: {pill:?}");
    // Cancel is a text button: its label is in the accent colour and no face sits behind it
    let cancel = dl.ops.iter().find_map(|o| if let Op::Text { color, text, .. } = o { (text == "Cancel").then_some(*color) } else { None }).unwrap();
    assert_eq!(cancel, th.accent);
    // the boxes: a fill and a rule, and no outline of the box's own
    let field_fill = dl.ops.iter().filter(|o| matches!(o, Op::RoundRect(_, _, c) if *c == th.field)).count();
    assert_eq!(field_fill, 2, "two boxes");
    let tall: Vec<_> = dl.ops.iter().filter(|o| matches!(o, Op::Outline(r, ..) if r.h >= m.control_h() - 0.5 && r.w > 300.0)).collect();
    assert!(tall.is_empty(), "no outlined box: {tall:?}");
    let rules = dl.ops.iter().filter(|o| matches!(o, Op::Rect(r, c) if r.h < 4.0 && r.w > 300.0 && (*c == th.accent || *c == th.muted))).count();
    assert_eq!(rules, 2, "a rule under each box, the accent one on the box with the keyboard");
    // the same widgets in Classic: outlined boxes, solid buttons
    let classic = Look::default();
    let cl = picture(&classic, &scene);
    assert!(cl.ops.iter().any(|o| matches!(o, Op::Outline(r, ..) if r.w > 300.0 && r.h >= m.control_h() - 0.5)), "classic keeps its outlined boxes");
}

#[test]
fn the_dialog_is_large_rounded_and_raised_by_the_skins_rules_and_the_scrim_is_the_families() {
    let look = flavour("material-light");
    let dl = dialog_picture(&look);
    let big = dl.ops.iter().filter_map(|o| if let Op::RoundRect(r, rad, c) = o { (r.w > 250.0 && r.h > 100.0 && *c == look.theme.panel).then_some(*rad) } else { None }).fold(0.0f32, f32::max);
    assert!(big > 20.0, "a large corner radius from the skin's rule: {big}");
    assert!(dl.ops.iter().any(|o| matches!(o, Op::Shadow(..))), "the dialog is raised");
    let scrim = dl.ops.iter().filter_map(|o| if let Op::Rect(_, c) = o { Some(c[3]) } else { None }).find(|a| *a < 255 && *a > 0).unwrap();
    assert_eq!(scrim, Skin::material().dialog.scrim_alpha);
}

#[test]
fn every_flavour_draws_the_same_shapes_and_only_the_colours_change() {
    for (name, make) in [("widgets", scene as fn(&mut dyn Canvas, &Look, &Metrics, Rect)), ("dialog", |c: &mut dyn Canvas, l: &Look, m: &Metrics, a: Rect| {
        Dialog::ask(40, "Delete the share?", "Other computers lose it at once.", "Delete", true).draw(c, &l.theme, m, a)
    })] {
        let base = structure(&picture(&flavour(MATERIAL_FLAVOURS[0]), &make));
        for key in &MATERIAL_FLAVOURS[1..] {
            assert_eq!(structure(&picture(&flavour(key), &make)), base, "{name}: {key} has the shape of the family");
        }
        let (l, d) = (picture(&flavour("material-light"), &make).to_text(), picture(&flavour("material-dark"), &make).to_text());
        assert_ne!(l, d, "{name}: the colours differ");
    }
}

#[test]
fn no_widget_branches_on_the_family_the_look_comes_from_skin_tokens() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut seen = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name == "skin.rs" || name == "lib.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        for (i, l) in text.lines().enumerate() {
            if l.contains("Chrome::Material") && !l.trim_start().starts_with("//") {
                seen.push(format!("{name}:{}", i + 1));
            }
        }
    }
    assert!(seen.is_empty(), "a widget names the family instead of reading a token: {seen:?}");
}

/// Texts that are disabled on purpose carry no contrast rule (WCAG exempts them): the "Off" button of the scene.
const DISABLED: [&str; 1] = ["Off"];

#[test]
fn every_flavour_every_text_of_the_widgets_dialog_and_form_reads_at_aa_on_the_ground_it_is_drawn_on() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        for (what, d) in [("widgets", picture(&look, &scene)), ("dialog", dialog_picture(&look)), ("form", form_picture(&look))] {
            let bad: Vec<_> = d.text_pairs(look.theme.bg_top).into_iter().filter(|p| !DISABLED.contains(&p.text.as_str()) && p.ratio < p.needs()).map(|p| format!("{} {:.2}:1 needs {}", p.text, p.ratio, p.needs())).collect();
            assert!(bad.is_empty(), "{key} {what}: {bad:?}");
        }
    }
}

/// The Material roles of a flavour, read from its colours: surface, containers, on-colours, primary, tonal container, outline and error.
#[test]
fn every_flavour_is_a_material_token_set_neutral_surfaces_the_primary_only_as_accent_and_every_role_pair_reads() {
    for key in MATERIAL_FLAVOURS {
        let t = flavour(key).theme;
        let dark = t.id == iyakki_uikit::theme::ThemeId::Dark;
        let (surface, containers) = (t.bg_top, [t.card, t.card_hover, t.panel, t.field, t.well]);
        let (on_surface, primary, secondary_container, outline, error) = (t.text, t.accent, t.button, t.border, t.err);
        let on_primary = skins::label_on(&t, primary);
        let on_secondary = t.text;
        // the surface and its containers are neutral tints of one hue, never the primary's saturated fill
        for c in containers.iter().chain([&surface, &t.bg_bottom]) {
            let l = (u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])) / 3;
            assert!(if dark { l < 90 } else { l > 215 }, "{key}: a surface or container of a {} flavour is {l} bright ({c:?})", if dark { "dark" } else { "light" });
            let spread = c[..3].iter().max().unwrap() - c[..3].iter().min().unwrap();
            assert!(spread <= 40, "{key}: {c:?} is a saturated block, not a tinted surface");
        }
        for (n, g) in [("surface", surface), ("card", t.card), ("panel", t.panel), ("field", t.field)] {
            assert!(contrast(primary, g) >= 3.0, "{key}: primary on {n}");
            assert!(contrast(on_surface, g) >= 4.5, "{key}: on-surface on {n}");
            assert!(contrast(t.muted, g) >= 4.5, "{key}: muted on {n}");
            assert!(contrast(error, g) >= 3.0, "{key}: error on {n}");
        }
        assert!(contrast(on_primary, primary) >= 4.5, "{key}: on-primary");
        // the tonal container (the tonal button, a chip) is a pale tint of the primary with an on-colour that reads, and it stands off the card
        assert!(contrast(on_secondary, secondary_container) >= 4.5, "{key}: on-secondary-container");
        assert!(contrast(primary, secondary_container) >= 4.5, "{key}: the primary as a label on the tonal container (a chip)");
        assert!(contrast(t.muted, secondary_container) >= 4.5, "{key}: muted on the tonal container");
        let off = contrast(secondary_container, t.card);
        assert!((1.1..=3.0).contains(&off), "{key}: the tonal container is a tint of the primary, not a block: {off:.2}");
        assert!(contrast(t.card_sel, t.card) >= 1.1, "{key}: a selected row can be told from its card");
        assert!(contrast(on_surface, t.card_sel) >= 4.5, "{key}: the text of a selected row");
        assert!(contrast(primary, t.card_sel) >= 4.5, "{key}: the primary on a selected row");
        assert!(contrast(outline, surface) >= 1.3, "{key}: the outline shows on the surface");
        assert!(contrast(t.muted, t.field) >= 3.0 && contrast(primary, t.field) >= 3.0, "{key}: the rule under a field");
        for shade in [8, 12] {
            let lit = crate::effects::Tone::shaded(crate::effects::Base::Accent, shade).resolve(&t, primary);
            assert!(contrast(skins::label_on(&t, lit), lit) >= 4.5, "{key}: state layer {shade}");
        }
    }
}

/// A picture of the family drawn on the screen path: the shell hands an app the finished colours of the Look and the pixel canvas must put them on
/// the screen as they are (KI-1294: it ran them through the palette mapping of colours written in the Dark palette a second time, and a pale gold card
/// came out as the deep brown ink of its hue).
#[test]
fn every_flavour_reaches_the_screen_with_its_own_colours_through_the_pixel_canvas_whatever_theme_the_shell_has_set() {
    use iyakki_uikit::gfx::Gfx;
    use iyakki_uikit::ui::R;
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        let leaked = iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: key.to_string(), theme: look.theme }).expect("a theme slot is free");
        iyakki_uikit::theme::set_custom(Some(leaked));
        let (w, h) = (420u32, 520u32);
        let m = metrics_of(&look, w as f32, h as f32);
        let mut g = Gfx::new(w, h);
        {
            let mut rc = crate::raster::RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0);
            scene(&mut rc, &look, &m, Rect::new(0.0, 0.0, w as f32, h as f32));
        }
        let px = |x: u32, y: u32| {
            let i = ((y * g.width() + x) * 4) as usize;
            [g.rgba()[i], g.rgba()[i + 1], g.rgba()[i + 2]]
        };
        let near = |a: [u8; 3], b: [u8; 4]| (0..3).all(|i| (i32::from(a[i]) - i32::from(b[i])).abs() <= 6);
        let d = picture(&look, &scene);
        let card = d.ops.iter().find_map(|o| if let Op::RoundRect(r, _, c) = o { (*c == look.theme.card && r.w > 300.0).then_some(*r) } else { None }).expect("the card is drawn");
        let at = px((card.x + card.w / 2.0) as u32, (card.y + card.h - 8.0) as u32);
        assert!(near(at, look.theme.card), "{key}: the card is {at:?} on the screen, its colour is {:?}", look.theme.card);
        iyakki_uikit::theme::set_custom(None);
    }
}

#[test]
fn golden_pictures_of_the_core_widgets_in_the_light_and_the_dark_flavour() {
    let mut missing = Vec::new();
    for key in ["material-light", "material-dark"] {
        let look = flavour(key);
        for (what, d) in [("widgets", picture(&look, &scene)), ("dialog", dialog_picture(&look)), ("form", form_picture(&look))] {
            let r = std::panic::catch_unwind(|| golden(&format!("{key}-{what}"), &d));
            if r.is_err() {
                missing.push(format!("{key}-{what}"));
            }
        }
    }
    assert!(missing.is_empty(), "golden files to read: {missing:?}");
}
