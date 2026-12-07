//! F-SDK-806 and F-SDK-807: skin effects (glow, gradient fills, shadows, eased transitions) as data in the skin, degrading on the plain
//! canvas and in High contrast, held to the contrast limits, and the CSS-like text that reads and writes them.

use crate::canvas::Canvas;
use crate::effects::{self, Base, Fill, RadiusSpec, State, StateStyle, Tone, Transitions, Variant, MAX_RULES};
use crate::geom::Rect;
use crate::list::{ListCanvas, Op};
use crate::look::{Chrome, Look, Motion};
use crate::size::Metrics;
use crate::skin::{self, Class, Skin};
use crate::stylesheet;
use crate::theme::Theme;
use crate::tokens::Tokens;
use crate::widgets;
use iyakki_uikit::theme::{DARK, HIGH_CONTRAST, LIGHT};

fn metrics(skin: Skin, th: &Theme, motion: Motion) -> Metrics {
    let mut look = Look::default();
    look.theme = *th;
    look.surface = Skin::surface(skin.chrome, &look.surface);
    look.motion = motion;
    Metrics::new(400.0, 300.0, 1.0, 1.0, false).with_tokens(Tokens::of(&look)).with_skin(skin)
}

fn ops_of(f: &mut dyn FnMut(&mut dyn Canvas)) -> Vec<Op> {
    let mut c = ListCanvas::new(400.0, 300.0);
    f(&mut c);
    c.finish().ops
}

fn count(ops: &[Op], f: impl Fn(&Op) -> bool) -> usize {
    ops.iter().filter(|o| f(o)).count()
}

#[test]
fn classic_and_compact_have_no_effects_and_futuristic_has_them_as_data() {
    assert!(Skin::classic().rules().all().is_empty() && Skin::compact().rules().all().is_empty());
    assert!(!Skin::classic().animate && !Skin::compact().animate);
    let f = Skin::futuristic();
    assert!(f.animate && f.rules().all().len() <= MAX_RULES && !f.rules().all().is_empty());
    // the primary button lights up on hover and press, the selected row glows, a bar glows
    let hover = f.rules().resolve(Class::Button, Variant::Primary, State::Hover);
    assert!(hover.glow.unwrap() > 1.0 && hover.fill.is_some(), "the cascade keeps the rest fill and the hover glow");
    assert!(f.rules().resolve(Class::Row, Variant::Any, State::Selected).glow.is_some());
    assert!(f.glow_of(Class::Bar) > 0.0);
}

#[test]
fn the_cascade_puts_a_more_specific_selector_over_a_general_one_field_by_field() {
    let s = Skin::classic()
        .with_rule(Class::Button, Variant::Any, State::Hover, StateStyle { shadow: Some(1.0), fill: Some(Fill { top: Tone::of(Base::Card), bottom: Tone::of(Base::Card), across: false, radial: false }), ..Default::default() })
        .unwrap()
        .with_rule(Class::Button, Variant::Primary, State::Hover, StateStyle { shadow: Some(2.0), ..Default::default() })
        .unwrap();
    let r = s.rules().resolve(Class::Button, Variant::Primary, State::Hover);
    assert_eq!(r.shadow, Some(2.0));
    assert!(r.fill.is_some(), "the fill of the general rule stays");
    assert_eq!(s.rules().resolve(Class::Button, Variant::Any, State::Hover).shadow, Some(1.0));
    assert!(s.rules().resolve(Class::Card, Variant::Any, State::Hover).is_empty());
    // a glow of the plain class is the class's own glow, one place for it
    let g = Skin::classic().with_rule(Class::Card, Variant::Any, State::Rest, StateStyle { glow: Some(1.5), ..Default::default() }).unwrap();
    assert_eq!(g.glow_of(Class::Card), 1.5);
    assert!(g.rules().all().is_empty());
}

#[test]
fn a_skin_holds_at_most_sixteen_rules_and_says_so() {
    let mut s = Skin::classic();
    let mut last = Ok(());
    for c in Class::ALL {
        for st in State::ALL {
            if st == State::Rest {
                continue;
            }
            last = s.with_rule(c, Variant::Any, st, StateStyle { shadow: Some(1.0), ..Default::default() }).map(|n| s = n);
        }
    }
    assert!(last.is_err_and(|e| e.contains("at most 16")));
    assert_eq!(s.rules().all().len(), MAX_RULES);
}

#[test]
fn the_classic_skin_draws_exactly_what_a_plain_rounded_rectangle_draws() {
    let th = DARK;
    let m = metrics(Skin::classic(), &th, Motion::Full);
    let r = Rect::new(10.0, 10.0, 200.0, 60.0);
    let a = ops_of(&mut |c| effects::fill_class(c, &m, &th, r, 6.0, th.card, Class::Card));
    let b = ops_of(&mut |c| c.rrect(r, 6.0, th.card));
    assert_eq!(a, b);
    let bar_a = ops_of(&mut |c| effects::bar(c, &m, &th, r, 2.0, th.accent));
    assert_eq!(bar_a, ops_of(&mut |c| c.rrect(r, 2.0, th.accent)));
    // the pair is the theme's cyan and magenta
    assert_eq!(effects::accent_pair(&m, &th), (th.cyan, th.magenta));
}

#[test]
fn the_futuristic_skin_shades_panels_and_bars_and_draws_a_glow_under_a_bar() {
    let th = DARK;
    let m = metrics(Skin::futuristic(), &th, Motion::Full);
    let r = Rect::new(10.0, 10.0, 200.0, 60.0);
    let panel = ops_of(&mut |c| {
        widgets::surface_class(c, &th, &m, r, th.panel, crate::tokens::Radius::Lg, true, Class::Dialog);
    });
    assert!(count(&panel, |o| matches!(o, Op::Gradient(..))) >= 1, "the dialog is shaded");
    let bar = ops_of(&mut |c| effects::bar(c, &m, &th, Rect::new(10.0, 10.0, 8.0, 80.0), 2.0, th.cyan));
    assert!(count(&bar, |o| matches!(o, Op::Gradient(..))) == 1 && count(&bar, |o| matches!(o, Op::Shadow(..))) == 1, "{bar:?}");
}

#[test]
fn in_high_contrast_every_effect_is_off_and_nothing_animates() {
    let th = HIGH_CONTRAST;
    let m = metrics(Skin::futuristic(), &th, Motion::Full);
    assert!(!effects::live(&th));
    assert_eq!(effects::motion_ms(&m, &th), 0);
    let v = effects::visual(&m, &th, Class::Button, Variant::Primary, State::Hover, th.accent, 0.0);
    assert!(v.fill.is_none() && v.glow == 0.0 && v.shadow == 0.0);
    let r = Rect::new(0.0, 0.0, 100.0, 40.0);
    let ops = ops_of(&mut |c| effects::bar(c, &m, &th, r, 2.0, th.cyan));
    assert_eq!(count(&ops, |o| matches!(o, Op::Gradient(..))), 0);
}

#[test]
fn the_motion_time_follows_the_skin_switch_and_the_looks_reduced_motion() {
    let th = DARK;
    assert!(effects::motion_ms(&metrics(Skin::futuristic(), &th, Motion::Full), &th) > 0);
    assert_eq!(effects::motion_ms(&metrics(Skin::futuristic(), &th, Motion::Reduced), &th), 0, "reduced motion");
    assert_eq!(effects::motion_ms(&metrics(Skin::classic(), &th, Motion::Full), &th), 0, "the classic skin does not animate");
    let mut off = Skin::futuristic();
    off.animate = false;
    assert_eq!(effects::motion_ms(&metrics(off, &th, Motion::Full), &th), 0, "transitions: off");
}

#[test]
fn a_transition_is_a_function_of_the_hosts_time_and_nothing_else() {
    let mut t = Transitions::new();
    let dur = 120;
    assert_eq!(t.level(1, false, 1000, dur), 0.0, "seen the first time: at its target, no fade in");
    assert_eq!(t.level(1, true, 1000, dur), 0.0, "turned on now: still at the start");
    let half = t.level(1, true, 1060, dur);
    assert!(half > 0.4 && half < 0.6, "{half}");
    assert!(t.busy(1060, dur));
    assert_eq!(t.level(1, true, 1120, dur), 1.0);
    assert!(!t.busy(1120, dur));
    // turned off half-way back from where it was, not from 1
    let _ = t.level(1, false, 2000, dur);
    let back = t.level(1, false, 2060, dur);
    assert!(back < 0.6 && back > 0.4, "{back}");
    // reversed in mid flight: it starts from where it is
    let mut u = Transitions::new();
    u.level(2, false, 0, dur);
    u.level(2, true, 0, dur);
    let mid = u.level(2, true, 60, dur);
    let again = u.level(2, false, 60, dur);
    assert!((again - mid).abs() < 0.01, "{again} {mid}");
    // no duration: at once
    let mut z = Transitions::new();
    z.level(3, false, 0, 0);
    assert_eq!(z.level(3, true, 1, 0), 1.0);
    assert!(!z.busy(1, 0));
}

#[test]
fn two_looks_mix_between_each_other() {
    let th = DARK;
    let m = metrics(Skin::futuristic(), &th, Motion::Full);
    let rest = effects::visual(&m, &th, Class::Button, Variant::Primary, State::Rest, th.accent, 0.0);
    let hover = effects::visual(&m, &th, Class::Button, Variant::Primary, State::Hover, th.accent, 0.0);
    assert_eq!(effects::Visual::mix(&rest, &hover, 0.0), rest);
    assert_eq!(effects::Visual::mix(&rest, &hover, 1.0), hover);
    let mid = effects::Visual::mix(&rest, &hover, 0.5);
    assert!(mid.glow > rest.glow && mid.glow < hover.glow);
}

#[test]
fn the_futuristic_effects_pass_the_contrast_check_in_every_built_in_theme_and_the_custom_one() {
    let mut themes: Vec<Theme> = vec![DARK, LIGHT, HIGH_CONTRAST];
    themes.push(skin::parse_theme(skin::SAMPLE_THEME).unwrap());
    for t in &themes {
        let bad = effects::check_skin(&Skin::futuristic(), t);
        assert!(bad.is_empty(), "{bad:?}");
    }
}

#[test]
fn a_fill_that_makes_text_unreadable_is_a_problem_with_its_selector() {
    let s = Skin::classic()
        .with_rule(Class::Card, Variant::Any, State::Hover, StateStyle { fill: Some(Fill { top: Tone::parse("#ffffff").unwrap(), bottom: Tone::parse("#fefefe").unwrap(), across: false, radial: false }), ..Default::default() })
        .unwrap();
    let bad = effects::check_skin(&s, &DARK);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert_eq!(bad[0].selector(), "card:hover");
    assert!(bad[0].what.contains("to 1"));
    // a bar carries no text: any colour is fine; `self` is only for a bar
    let b = Skin::classic().with_rule(Class::Bar, Variant::Any, State::Rest, StateStyle { fill: Some(Fill { top: Tone::parse("#ffffff").unwrap(), bottom: Tone::parse("self-10").unwrap(), across: false, radial: false }), ..Default::default() }).unwrap();
    assert!(effects::check_skin(&b, &DARK).is_empty());
    let own = Skin::classic().with_rule(Class::Card, Variant::Any, State::Rest, StateStyle { fill: Some(Fill { top: Tone::parse("self").unwrap(), bottom: Tone::parse("card").unwrap(), across: false, radial: false }), ..Default::default() }).unwrap();
    assert!(effects::check_skin(&own, &DARK)[0].what.contains("self"));
    // ranges
    let r = Skin::classic().with_rule(Class::Card, Variant::Any, State::Hover, StateStyle { radius: Some(RadiusSpec::Px(99.0)), ..Default::default() }).unwrap();
    assert!(effects::check_skin(&r, &DARK)[0].what.contains("radius"));
}

#[test]
fn tones_read_and_write_back_and_refuse_nonsense() {
    for t in ["accent", "accent+12", "card-8", "#aabbcc", "self+18", "card_sel-4"] {
        assert_eq!(Tone::parse(t).unwrap().text(), t);
    }
    for bad in ["", "blue", "accent+", "accent+500", "#12345", "#gggggg", "accent*2"] {
        assert!(Tone::parse(bad).is_err(), "{bad}");
    }
    let lighter = Tone::parse("accent+50").unwrap().resolve(&DARK, DARK.accent);
    assert!(lighter[0] >= DARK.accent[0] && lighter[1] >= DARK.accent[1]);
    assert!(Fill::parse("linear(accent, card-4)").is_ok() && Fill::parse("linear(accent)").is_err() && Fill::parse("radial(a,b)").is_err());
}

#[test]
fn every_preset_survives_both_texts_unchanged() {
    for ch in Chrome::ALL {
        let s = Skin::preset(*ch);
        assert_eq!(Skin::from_text(&s.to_text()).unwrap(), s, "{ch:?} as key = value");
        let css = stylesheet::to_css(&s);
        let back = stylesheet::parse(&css).unwrap_or_else(|e| panic!("{ch:?}: {e:?}\n{css}"));
        assert_eq!(back.skin, s, "{ch:?} as CSS-like text\n{css}");
        assert!(back.theme.is_none());
    }
}

#[test]
fn the_documented_example_reads_into_the_skin() {
    let text = "/* a comment */\nskin { base: futuristic; glow: 1; panel-alpha: 230; transitions: off; pair: accent, magenta }\n\
button.primary:hover { glow: 0.6; radius: 8; fill: linear(accent+10, accent-10); }\ndialog { radius: lg; line: normal; }\nbar { glow: 0.25 }\n";
    let sheet = stylesheet::parse(text).unwrap();
    let s = sheet.skin;
    assert_eq!((s.chrome, s.panel_alpha, s.animate), (Chrome::Futuristic, 230, false));
    let h = s.rules().resolve(Class::Button, Variant::Primary, State::Hover);
    assert_eq!((h.glow, h.radius), (Some(0.6), Some(RadiusSpec::Px(8.0))));
    assert_eq!(h.fill.unwrap().top.text(), "accent+10");
    assert_eq!(s.class(Class::Dialog).radius, Some(crate::tokens::Radius::Lg));
    assert_eq!(s.glow_of(Class::Bar), 0.25);
    assert_eq!(s.pair().0.text(), "accent");
    // and it writes back to the same skin
    assert_eq!(stylesheet::parse(&stylesheet::to_css(&s)).unwrap().skin, s);
    assert_eq!(Skin::from_text(&s.to_text()).unwrap(), s);
}

#[test]
fn a_theme_block_is_read_and_checked_like_any_custom_theme() {
    let ok = "theme { name: Dusk; base: dark; accent: #b79cff; }\nskin { base: futuristic }\n";
    let sheet = stylesheet::parse(ok).unwrap();
    assert_eq!(sheet.theme.unwrap().accent[..3], [0xb7, 0x9c, 0xff]);
    skin::check_theme(&sheet.theme.unwrap()).unwrap();
    // a palette below the limits is refused, with the position of its block
    let bad = "\ntheme { base: dark; text: #202020; }\n";
    let e = stylesheet::parse(bad).unwrap_err();
    assert!(e.iter().any(|x| x.line == 2 && x.col == 1 && x.msg.starts_with("theme:")), "{e:?}");
}

#[test]
fn a_text_with_mistakes_is_refused_with_every_line_and_column() {
    let text = "skin { base: neon; glow: 9 }\nbutton:hovr { glow: 1 }\nwidget { glow: 1 }\nbutton { speed: 3; glow: ; }\ncard { fill: linear(accent) }\nrow {\n";
    let e = stylesheet::parse(text).unwrap_err();
    let at = |l: usize, c: usize| e.iter().any(|x| x.line == l && x.col == c);
    assert!(at(1, 8), "base: {e:?}");
    assert!(at(1, 20), "glow range: {e:?}");
    assert!(at(2, 1), "state: {e:?}");
    assert!(at(3, 1), "class: {e:?}");
    assert!(at(4, 10), "unknown name: {e:?}");
    assert!(at(5, 8), "fill: {e:?}");
    assert!(at(6, 1), "never closed: {e:?}");
    assert!(e.iter().all(|x| !x.msg.is_empty()));
    assert!(e[0].to_string().starts_with("line 1, column 8: "));
}

#[test]
fn a_fill_below_the_text_contrast_is_refused_at_its_selector() {
    let text = "card {\n  glow: 0.5;\n}\ncard:hover { fill: linear(#ffffff, #fafafa); }\n";
    let e = stylesheet::parse(text).unwrap_err();
    assert!(e.iter().any(|x| x.line == 4 && x.col == 1 && x.msg.contains("card:hover")), "{e:?}");
    // the same fill is fine on a bar
    assert!(stylesheet::parse("bar { fill: linear(#ffffff, #fafafa); }").is_ok());
}

#[test]
fn the_reader_never_panics_and_stops_at_its_size_limit() {
    for t in ["", "{", "}", "{}", "a{", "skin{base", "skin{base:", "/*", "/* x */", "button.primary:hover{fill:linear(", "\u{0}", "skin { base: futuristic } }", ";;;", "skin {{ }}", "😀 { glow: 1 }", "button:{glow:1}"] {
        let _ = stylesheet::parse(t);
    }
    let big = "a".repeat(stylesheet::MAX_BYTES + 1);
    assert!(stylesheet::parse(&big).unwrap_err()[0].msg.contains("bigger"));
    assert!(Skin::from_text(&big).is_err());
}

#[test]
fn the_worked_sample_sheet_reads_and_passes_its_own_checks() {
    let sheet = stylesheet::parse(stylesheet::SAMPLE_SHEET).unwrap_or_else(|e| panic!("{e:?}"));
    let t = sheet.theme.expect("the sample has a theme");
    skin::check_theme(&t).unwrap();
    assert!(effects::check_skin(&sheet.skin, &t).is_empty());
    assert!(sheet.skin.glow > 1.0 && !sheet.skin.rules().all().is_empty());
}

#[test]
fn a_glow_card_has_a_halo_in_the_accent_and_an_edge_that_grows_with_the_glow_and_none_in_high_contrast() {
    let th = DARK;
    let m = metrics(Skin::classic(), &th, Motion::Full);
    let r = Rect::new(10.0, 10.0, 200.0, 100.0);
    let edge = |glow: f32, th: &Theme| {
        let ops = ops_of(&mut |c| {
            effects::glow_card(c, &m, th, r, glow);
        });
        let halos = count(&ops, |o| matches!(o, Op::Shadow(..)));
        let alpha = ops.iter().find_map(|o| if let Op::Outline(_, _, _, c) = o { Some(c[3]) } else { None }).unwrap();
        (halos, alpha)
    };
    let (halos_low, a_low) = edge(0.1, &th);
    let (halos_high, a_high) = edge(1.0, &th);
    assert_eq!((halos_low, halos_high), (1, 1), "the halo does not depend on the skin's rules");
    assert!(a_high > a_low, "{a_low} then {a_high}");
    assert_eq!(edge(1.0, &HIGH_CONTRAST), (0, 255));
}
