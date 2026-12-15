//! F-SDK-800 and 802: skins (chrome) and themes (colour) chosen independently. The three skins, a skin as plain data, the classic skin drawing exactly what
//! the widgets always drew, every built-in theme and a custom one with every skin at five sizes and text 1x and 3x (nothing overflows, every pair reads),
//! a custom theme that fails the contrast limits refused with its reason, and a live switch of either that redraws on the next frame.

use crate::canvas::Canvas;
use crate::dialogparts::Footer;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::{Chrome, Look};
use crate::modal::{Dialog, DialogSize};
use crate::modalform::ModalForm;
use crate::size::Metrics;
use crate::skin::{self, BarStyle, ButtonStyle, Class, ClassStyle, Skin};
use crate::tokens::{Radius, Tokens};
use crate::widgetcheck_tests::*;
use crate::widgets;
use iyakki_uikit::usertheme::contrast;

fn m_of(look: &Look, w: f32, h: f32, touch: bool, scale: f32) -> Metrics {
    Metrics::new(w, h, 1.0, scale, touch).with_tokens(Tokens::of(look)).with_skin(Skin::of(look))
}

fn draw_look(look: &Look, w: f32, h: f32, touch: bool, scale: f32, f: &mut dyn FnMut(&mut dyn Canvas, &crate::theme::Theme, &Metrics, Rect)) -> DisplayList {
    let m = m_of(look, w, h, touch, scale);
    let mut c = ListCanvas::new(w, h);
    f(&mut c, &look.theme, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

/// Every built-in theme and the custom sample, with every skin: `(label, look)`.
fn matrix() -> Vec<(String, Look)> {
    let mut themes: Vec<(String, crate::theme::Theme)> = skin::builtin_themes().into_iter().map(|(_, n, t)| (n.to_string(), t)).collect();
    themes.push(("Dusk (custom)".into(), skin::parse_theme(skin::SAMPLE_THEME).expect("the sample theme passes its own validator")));
    let mut out = Vec::new();
    for (tn, t) in &themes {
        for ch in Chrome::ALL {
            out.push((format!("{tn} x {}", ch.key()), skin::compose(&Look::default(), t, *ch)));
        }
    }
    out
}

#[test]
fn the_three_skins_exist_and_the_classic_one_is_what_the_widgets_always_drew() {
    assert_eq!(Skin::default(), Skin::classic());
    assert_eq!(Skin::of(&Look::default()), Skin::classic());
    let (c, k, f) = (Skin::classic(), Skin::compact(), Skin::futuristic());
    assert_eq!((c.button, c.primary, c.header, c.footer, c.glow, c.panel_alpha), (ButtonStyle::Solid, ButtonStyle::Solid, BarStyle::Plain, BarStyle::Plain, 0.0, 255));
    assert_eq!(k.chrome, Chrome::Compact);
    assert!(f.glow > 0.0 && f.panel_alpha < 255 && f.header == BarStyle::Band && f.button == ButtonStyle::Outline && f.primary == ButtonStyle::Pill);
    assert_eq!(Skin::surface(Chrome::Compact, &Look::default().surface).spacing, crate::look::Spacing::Tight);
    let fs = Skin::surface(Chrome::Futuristic, &Look::default().surface);
    assert!(fs.glass && fs.shape == crate::look::Shape::Round && fs.edge == crate::look::Edge::Thin);
}

#[test]
fn with_the_classic_skin_every_shared_widget_draws_exactly_what_it_drew_without_a_skin() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let plain = Metrics::new(w, h, 1.0, scale, touch);
            let classic = plain.with_skin(Skin::classic());
            let th = Look::default().theme;
            let draw = |m: &Metrics| {
                let mut c = ListCanvas::new(w, h);
                let r = Rect::new(0.0, 0.0, w, h);
                widgets::button(&mut c, &th, m, Rect::new(10.0, 10.0, 120.0, 40.0), "Save", 1, true);
                widgets::button(&mut c, &th, m, Rect::new(10.0, 60.0, 120.0, 40.0), "Cancel", 2, false);
                widgets::row(&mut c, &th, m, Rect::new(10.0, 110.0, 200.0, 40.0), "A row", true, 3);
                widgets::panel(&mut c, &th, m, Rect::new(10.0, 160.0, 200.0, 80.0));
                Dialog::confirm(700, "Delete", "Sure?", "Delete", true).draw(&mut c, &th, m, r);
                ModalForm::new(800, "Add").text("Name", "", "hint").draw(&mut c, &th, m, r);
                c.finish()
            };
            assert_eq!(draw(&plain), draw(&classic), "{w}x{h} text {scale}");
        }
    }
}

#[test]
fn a_skin_is_plain_data_that_round_trips_and_a_bad_one_is_refused_with_its_lines() {
    for s in [Skin::classic(), Skin::compact(), Skin::futuristic()] {
        assert_eq!(Skin::from_text(&s.to_text()).unwrap(), s, "{}", s.to_text());
    }
    let tuned = Skin::futuristic().with_class(Class::Dialog, ClassStyle { radius: Some(Radius::Sm), glow: Some(2.0), ..Default::default() }).with_class(Class::Button, ClassStyle { button: Some(ButtonStyle::Ghost), ..Default::default() });
    assert_eq!(Skin::from_text(&tuned.to_text()).unwrap(), tuned);
    let one = Skin::from_text("base = classic\nbutton = pill\ndialog.radius = lg\n").unwrap();
    assert_eq!(one.button, ButtonStyle::Pill);
    assert_eq!(one.class(Class::Dialog).radius, Some(Radius::Lg));
    let bad = Skin::from_text("base = neon\nglow = 9\npanel_alpha = 10\nicon_weight = 0\nbutton = 3d\nwidget.radius = sm\ndialog.corner = x\nnonsense\n").unwrap_err();
    assert_eq!(bad.len(), 8, "{bad:?}");
    assert!(bad[0].starts_with("line 1:") && bad[2].contains("200"), "{bad:?}");
    assert!(Skin::from_text(&"x".repeat(5000)).is_err());
}

#[test]
fn a_skin_travels_in_a_look_file_and_a_look_of_before_reads_and_writes_back_unchanged() {
    let classic = Look::default().to_text();
    assert!(!classic.contains("chrome"), "the classic text has no new key");
    assert_eq!(Look::from_text(&classic).unwrap().surface.chrome, Chrome::Classic);
    let f = skin::compose(&Look::default(), &Look::default().theme, Chrome::Futuristic);
    let text = f.to_text();
    assert!(text.contains("chrome = futuristic") && text.contains("glass = on"));
    let back = Look::from_text(&text).unwrap();
    assert_eq!(back.surface, f.surface);
    assert!(Look::from_text(&text.replace("chrome = futuristic", "chrome = neon")).is_err());
}

#[test]
fn theme_and_skin_are_chosen_independently_and_nothing_else_of_the_look_changes() {
    let mut base = Look::default();
    base.dock.size = 77;
    base.surface.parallel_draw = true;
    for (_, _, t) in skin::builtin_themes() {
        for ch in Chrome::ALL {
            let l = skin::compose(&base, &t, *ch);
            assert_eq!(l.theme.id, t.id);
            assert_eq!(format!("{:?}", l.theme), format!("{t:?}"));
            assert_eq!(l.surface.chrome, *ch);
            assert_eq!(l.dock.size, 77, "the person's dock stays");
            assert!(l.surface.parallel_draw, "the drawing choice stays");
        }
    }
    assert!(skin::is_high_contrast(&skin::compose(&base, crate::theme::ThemeId::HighContrast.theme(), Chrome::Futuristic)));
}

#[test]
fn a_custom_theme_from_data_passes_and_one_below_the_contrast_limits_is_refused_with_the_reason() {
    let t = skin::parse_theme(skin::SAMPLE_THEME).expect("the sample passes");
    assert_eq!(t.bg_top, [0x17, 0x11, 0x2b, 255]);
    skin::check_theme(&t).unwrap();
    // text nearly the colour of the ground
    let bad = skin::SAMPLE_THEME.replace("name = Dusk", "name = Faint\ntext = #2a2150");
    let why = skin::parse_theme(&bad).unwrap_err();
    assert!(why.iter().any(|w| w.contains("text") && w.contains("needs at least 4.5")), "{why:?}");
    // an accent that does not stand out from the card
    let flat = skin::SAMPLE_THEME.replace("accent = #b79cff", "accent = #2a2058");
    assert!(skin::parse_theme(&flat).unwrap_err().iter().any(|w| w.contains("accent")));
    // not even a colour
    assert!(skin::parse_theme("name = X\nbase = dark\ntext = red\n").is_err());
    assert!(skin::parse_theme("name = X\nbase = dark\nfont = big\n").is_err(), "an unknown key is refused");
}

#[test]
fn every_theme_with_every_skin_keeps_the_ink_readable_on_the_panel_the_label_on_the_accent_and_the_focus_ring() {
    for (name, l) in matrix() {
        let (t, s) = (&l.theme, Skin::of(&l));
        let glass = l.surface.glass;
        assert!(skin::text_on_panel(t, &s, glass) >= 4.5, "{name}: text on the panel");
        let panel = if glass { skin::composite([t.panel[0], t.panel[1], t.panel[2], s.panel_alpha], t.bg_top) } else { t.panel };
        assert!(contrast(t.muted, panel) >= 4.5, "{name}: muted on the panel");
        assert!(contrast(t.err, panel) >= 3.0, "{name}: error on the panel");
        assert!(contrast(t.accent, panel) >= 3.0, "{name}: the focus ring against the panel");
        assert!(contrast(iyakki_uikit::skins::label_on(t, t.accent), t.accent) >= 4.5, "{name}: the label on the primary button");
        assert!(contrast(iyakki_uikit::skins::label_on(t, t.err), t.err) >= 3.0, "{name}: the label on a danger button");
        assert!(s.panel_alpha >= skin::MIN_PANEL_ALPHA);
    }
}

#[test]
fn every_theme_with_every_skin_draws_the_dialogs_and_widgets_inside_the_pane_at_five_sizes_and_text_1x_and_3x() {
    let long = "A title long enough to wrap in a narrow pane at the largest text size";
    for (name, look) in matrix() {
        let mut dialogs: Vec<Dialog> = Vec::new();
        for f in [Footer::Ok, Footer::YesNo, Footer::SaveCancel, Footer::ConfirmCancel, Footer::CloseOnly] {
            dialogs.push(Dialog::with_footer(100, "Title", f).subtitle("Sub").closable().text("Body words of the dialog."));
        }
        dialogs.push(Dialog::with_footer(100, long, Footer::SaveCancel).size(DialogSize::Sheet).list(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n"]));
        let mut busy = Dialog::with_footer(100, "Busy", Footer::SaveCancel);
        busy.set_busy(Some("Working"));
        busy.set_error(Some("It went wrong"));
        dialogs.push(busy);
        for &(w, h, touch) in &SIZES {
            for scale in SCALES {
                let area = Rect::new(0.0, 0.0, w, h);
                let m = m_of(&look, w, h, touch, scale);
                let who = format!("{name} {w}x{h} text {scale}");
                for d in &dialogs {
                    let _ = draw_look(&look, w, h, touch, scale, &mut |c, th, m, r| d.draw(c, th, m, r));
                    let dl = draw_look(&look, w, h, touch, scale, &mut |c, th, m, r| d.draw(c, th, m, r));
                    check_hits(&dl, area, &m, &who);
                    check_ink_inside(&dl, area, &who);
                }
                let old = Dialog::confirm(100, "Delete", "Sure?", "Delete", true);
                let dl = draw_look(&look, w, h, touch, scale, &mut |c, th, m, r| old.draw(c, th, m, r));
                check_hits(&dl, area, &m, &who);
                check_ink_inside(&dl, area, &who);
                let form = ModalForm::new(800, "Add").with_note("Where to get it.").text("Name", "", "hint").secret("Key", "kept").number("N", "1", None, None, "");
                let dl = draw_look(&look, w, h, touch, scale, &mut |c, th, m, r| form.draw(c, th, m, r));
                check_hits(&dl, area, &m, &who);
                check_ink_inside(&dl, area, &who);
                let dl = draw_look(&look, w, h, touch, scale, &mut |c, th, m, r| {
                    widgets::button(c, th, m, Rect::new(8.0, 8.0, 120.0, 10.0), "Go", 1, true);
                    widgets::button(c, th, m, Rect::new(8.0, 80.0, 120.0, 10.0), "Other", 2, false);
                    widgets::row(c, th, m, Rect::new(8.0, 150.0, r.w - 16.0, 10.0), "A row of the list", false, 3);
                });
                check_hits(&dl, area, &m, &who);
                check_ink_inside(&dl, area, &who);
            }
        }
    }
}

#[test]
fn a_skin_does_not_change_the_layout_beyond_its_declared_density() {
    // the same dialog in the classic and the futuristic skin has the same button rectangles: only compact is allowed to be denser
    let d = Dialog::with_footer(100, "Title", Footer::SaveCancel).text("Body words of the dialog.");
    let rects = |ch: Chrome| {
        let l = skin::compose(&Look::default(), &Look::default().theme, ch);
        let dl = draw_look(&l, 800.0, 480.0, false, 1.0, &mut |c, th, m, r| d.draw(c, th, m, r));
        (hit_named(&dl, "Save").0, hit_named(&dl, "Cancel").0)
    };
    assert_eq!(rects(Chrome::Classic), rects(Chrome::Futuristic));
    let (cs, _) = rects(Chrome::Classic);
    let (ks, _) = rects(Chrome::Compact);
    assert!(ks.w <= cs.w && ks.h <= cs.h, "compact is denser, never larger");
}

fn count(d: &DisplayList, f: impl Fn(&Op) -> bool) -> usize {
    d.ops.iter().filter(|o| f(o)).count()
}

#[test]
fn the_futuristic_skin_draws_glow_an_edge_a_band_outline_buttons_and_frosts_the_panel_and_the_classic_does_not() {
    let d = Dialog::with_footer(100, "Title", Footer::SaveCancel).closable().text("Body");
    let classic = draw_look(&Look::default(), 800.0, 480.0, false, 1.0, &mut |c, th, m, r| d.draw(c, th, m, r));
    let f = skin::compose(&Look::default(), &Look::default().theme, Chrome::Futuristic);
    let fut = draw_look(&f, 800.0, 480.0, false, 1.0, &mut |c, th, m, r| d.draw(c, th, m, r));
    assert_eq!(count(&classic, |o| matches!(o, Op::Gradient(..) | Op::Blur(..) | Op::Shadow(..))), 0);
    assert!(count(&fut, |o| matches!(o, Op::Gradient(..))) >= 1, "the header band");
    assert!(count(&fut, |o| matches!(o, Op::Blur(..))) >= 1, "glass asks the canvas to blur (a flat canvas ignores it)");
    assert!(count(&fut, |o| matches!(o, Op::Shadow(..))) >= 1, "the accent glow");
    assert!(count(&fut, |o| matches!(o, Op::Outline(..))) > count(&classic, |o| matches!(o, Op::Outline(..))), "luminous edges and outline buttons");
    // the panel is translucent over the blur but never below the readable floor (its fill is shaded a little: the caps of the shade count)
    const SHADE_SLACK: u8 = 24;
    let th = f.theme;
    let alphas: Vec<u8> = fut.ops.iter().filter_map(|o| if let Op::RoundRect(_, _, c) = o { (c[..3].iter().zip(&th.panel[..3]).all(|(a, b)| a.abs_diff(*b) <= SHADE_SLACK)).then_some(c[3]) } else { None }).collect();
    assert!(alphas.iter().all(|a| *a >= skin::MIN_PANEL_ALPHA) && alphas.iter().any(|a| *a < 255), "{alphas:?}");
}

#[test]
fn an_app_overrides_one_widget_class_in_one_place_and_only_that_class_changes() {
    let l = Look::default();
    let th = l.theme;
    let button = |s: Skin| {
        let m = m_of(&l, 800.0, 480.0, false, 1.0).with_skin(s);
        let mut c = ListCanvas::new(800.0, 480.0);
        widgets::button(&mut c, &th, &m, Rect::new(0.0, 0.0, 120.0, 40.0), "Go", 1, false);
        widgets::row(&mut c, &th, &m, Rect::new(0.0, 60.0, 120.0, 40.0), "Row", false, 2);
        c.finish()
    };
    let base = button(Skin::classic());
    let ghost = button(Skin::classic().with_class(Class::Button, ClassStyle { button: Some(ButtonStyle::Ghost), ..Default::default() }));
    assert!(count(&ghost, |o| matches!(o, Op::RoundRect(..))) < count(&base, |o| matches!(o, Op::RoundRect(..))), "the ghost button has no face");
    let round = button(Skin::classic().with_class(Class::Row, ClassStyle { radius: Some(Radius::Lg), ..Default::default() }));
    assert_ne!(round, base, "the row changed");
    assert_eq!(hit_named(&round, "Go"), hit_named(&base, "Go"), "the button did not");
}

#[test]
fn the_look_in_use_decides_the_skin_a_widget_gets_through_the_context() {
    use crate::desktop::{Arrangement, MemDock, MemWallpaper};
    use crate::host::Host;
    struct Probe;
    impl crate::app::UiApp for Probe {
        fn id(&self) -> &'static str {
            "p"
        }
        fn title(&self) -> String {
            "P".into()
        }
        fn event(&mut self, _: &crate::event::UiEvent, _: &mut crate::cx::UiCx) -> crate::app::Flow {
            crate::app::Flow::Stay
        }
        fn view(&mut self, c: &mut dyn Canvas, cx: &crate::cx::UiCx) {
            let m = cx.metrics();
            Dialog::with_footer(100, "Live", Footer::SaveCancel).text("x").draw(c, cx.colors(), &m, Rect::new(0.0, 0.0, 400.0, 300.0));
        }
    }
    let mut h = Host::new(Probe, Look::default(), Arrangement::single(400, 300), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    let before = h.record();
    assert_eq!(count(&before, |o| matches!(o, Op::Gradient(..))), 0);
    // theme and skin switched live, one after the other: the very next frame carries each
    let fut = skin::compose(&h.look, &h.look.theme, Chrome::Futuristic);
    h.set_look(fut.clone());
    let skinned = h.record();
    assert!(count(&skinned, |o| matches!(o, Op::Gradient(..))) >= 1, "the skin changed on the next frame");
    let light = skin::compose(&fut, crate::theme::ThemeId::Light.theme(), Chrome::Futuristic);
    h.set_look(light.clone());
    let themed = h.record();
    assert_ne!(themed, skinned, "the theme changed on the next frame");
    assert_eq!(count(&themed, |o| matches!(o, Op::Gradient(..))), count(&skinned, |o| matches!(o, Op::Gradient(..))), "and the skin stayed");
    h.set_look(skin::compose(&light, crate::theme::ThemeId::Light.theme(), Chrome::Classic));
    assert_eq!(count(&h.record(), |o| matches!(o, Op::Gradient(..))), 0, "back to classic");
}
