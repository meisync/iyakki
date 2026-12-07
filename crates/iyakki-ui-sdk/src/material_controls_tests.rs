//! F-SDK-813 and F-SDK-814: the Material family reaches the small controls (switch, slider, radio, tab bar) and every control draws a state layer (hover, press,
//! focus) and a ripple, all from skin tokens: `controls` and `state_layer`. The classic skin draws exactly what it drew before.

use crate::canvas::{Canvas, Hit, Role};
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::Phase;
use crate::formrows::{FormRow, FormRows};
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::{Metrics, PointerState};
use crate::skin::{ControlStyle, Skin, StateLayers};
use crate::skins::{self, MATERIAL_FLAVOURS};
use crate::tabs::TabStrip;
use crate::tokens::Tokens;
use crate::widgets::{self, ButtonSpec};
use iyakki_uikit::look::Motion;

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

fn metrics_of(look: &Look, p: PointerState) -> Metrics {
    Metrics::new(420.0, 300.0, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look)).with_pointer(p)
}

fn picture(look: &Look, p: PointerState, what: &mut dyn FnMut(&mut dyn Canvas, &Look, &Metrics)) -> DisplayList {
    let m = metrics_of(look, p);
    let mut c = ListCanvas::new(420.0, 300.0);
    what(&mut c, look, &m);
    c.finish()
}

fn none() -> PointerState {
    PointerState::default()
}

fn squares(d: &DisplayList) -> Vec<f32> {
    d.ops.iter().filter_map(|o| if let Op::RoundRect(r, rad, _) = o { ((r.w - r.h).abs() < 0.01 && (rad - r.w / 2.0).abs() < 0.01).then_some(r.w) } else { None }).collect()
}

fn switch_rows(on: bool) -> FormRows {
    let mut f = FormRows::new(500);
    f.set_rows(vec![FormRow::switch("wifi", "Wi-Fi", on)]);
    f
}

fn draw_rows(f: &mut FormRows, look: &Look, p: PointerState) -> DisplayList {
    picture(look, p, &mut |c, l, m| {
        f.draw(c, &l.theme, m, Rect::new(10.0, 10.0, 400.0, 280.0));
    })
}

fn lines(d: &DisplayList) -> usize {
    d.ops.iter().filter(|o| matches!(o, Op::Line(..))).count()
}

#[test]
fn only_the_material_skin_has_the_control_shape_and_the_state_layers() {
    for s in [Skin::classic(), Skin::compact(), Skin::futuristic()] {
        assert_eq!(s.controls, ControlStyle::Classic, "{:?}", s.chrome);
        assert_eq!(s.layers, StateLayers::default(), "{:?}", s.chrome);
        assert!(!s.layers.any());
    }
    let m = Skin::material();
    assert_eq!(m.controls, ControlStyle::Material);
    assert_eq!(m.layers, StateLayers { hover: 8, press: 12, focus: 12 });
    for k in MATERIAL_FLAVOURS {
        assert_eq!(Skin::of(&flavour(k)), m, "{k}: a flavour is colour only, the skin is the family's");
    }
}

#[test]
fn the_control_shape_and_the_layers_travel_in_the_skin_text_and_a_bad_layer_is_refused_with_its_line() {
    let s = Skin::material();
    let t = s.to_text();
    assert!(t.contains("controls = material") && t.contains("state_layer = 8, 12, 12"), "{t}");
    assert_eq!(Skin::from_text(&t).unwrap(), s);
    assert!(!Skin::classic().to_text().contains("controls") && !Skin::classic().to_text().contains("state_layer"), "the classic text is as before");
    let tuned = Skin::from_text("base = material\nstate_layer = 4, 6, 6\ncontrols = classic").unwrap();
    assert_eq!(tuned.layers, StateLayers { hover: 4, press: 6, focus: 6 });
    assert_eq!(tuned.controls, ControlStyle::Classic);
    let bad = Skin::from_text("state_layer = 8, 12\ncontrols = round\nstate_layer = 8, 12, 90").unwrap_err();
    assert_eq!(bad.len(), 3, "{bad:?}");
    assert!(bad[0].starts_with("line 1") && bad[1].starts_with("line 2") && bad[2].starts_with("line 3"), "{bad:?}");
}

#[test]
fn a_material_switch_is_an_outlined_track_with_a_small_knob_off_and_a_filled_track_with_a_big_knob_and_a_check_on() {
    let (light, classic) = (flavour("material-light"), Look::default());
    let (off, on) = (draw_rows(&mut switch_rows(false), &light, none()), draw_rows(&mut switch_rows(true), &light, none()));
    let (k_off, k_on) = (squares(&off), squares(&on));
    assert!(k_off.iter().cloned().fold(0.0, f32::max) < k_on.iter().cloned().fold(0.0, f32::max) * 0.8, "the knob grows when on: {k_off:?} {k_on:?}");
    assert_eq!(lines(&off), 0, "no check mark when off");
    assert_eq!(lines(&on), 2, "a check mark in the knob when on");
    assert!(on.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == light.theme.accent)), "the track is the accent when on");
    assert!(off.ops.iter().any(|o| matches!(o, Op::Outline(_, _, _, c) if *c == light.theme.muted)), "the track is outlined when off");
    // the classic switch keeps one knob size and no check
    let (c_off, c_on) = (draw_rows(&mut switch_rows(false), &classic, none()), draw_rows(&mut switch_rows(true), &classic, none()));
    assert_eq!(squares(&c_off).iter().cloned().fold(0.0, f32::max), squares(&c_on).iter().cloned().fold(0.0, f32::max));
    assert_eq!(lines(&c_on), 0);
    assert_ne!(off, c_off);
}

#[test]
fn a_material_slider_has_a_thicker_tonal_track_and_a_halo_under_the_pointer_and_the_classic_one_is_as_before() {
    let (light, classic) = (flavour("material-light"), Look::default());
    let mk = || {
        let mut f = FormRows::new(500);
        f.set_rows(vec![FormRow::slider("vol", "Volume", 0.0, 100.0, 5.0, 40.0)]);
        f
    };
    let rail_h = |d: &DisplayList| d.ops.iter().filter_map(|o| if let Op::RoundRect(r, _, _) = o { (r.w > 100.0 && r.h < 12.0).then_some(r.h) } else { None }).fold(0.0, f32::max);
    let (m, c) = (draw_rows(&mut mk(), &light, none()), draw_rows(&mut mk(), &classic, none()));
    assert!(rail_h(&m) > rail_h(&c), "{} {}", rail_h(&m), rail_h(&c));
    assert!(m.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, col) if *col == crate::effects::blend(light.theme.accent, light.theme.card, 0.76))), "the inactive part is a tint of the accent");
    // the pointer over the slider puts a halo (a larger round layer in the accent) round the handle
    let at = 500;
    let held = draw_rows(&mut mk(), &light, PointerState { hover: Some(at), ..none() });
    assert!(held.ops.len() > m.ops.len(), "a halo is drawn under the pointer");
    let plain = draw_rows(&mut mk(), &classic, PointerState { hover: Some(at), ..none() });
    assert_eq!(plain, c, "the classic skin draws nothing for the pointer");
}

#[test]
fn a_material_radio_marks_the_choice_with_its_dot_not_with_a_tinted_outlined_row() {
    let (light, classic) = (flavour("material-light"), Look::default());
    let mk = || {
        let mut f = FormRows::new(500);
        f.set_rows(vec![FormRow::radio("mode", "Mode", &["Saver", "Fast"], 1)]);
        f
    };
    let (m, c) = (draw_rows(&mut mk(), &light, none()), draw_rows(&mut mk(), &classic, none()));
    assert!(!m.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, col) if *col == light.theme.card_sel)), "no tinted row");
    assert!(c.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, col) if *col == classic.theme.card_sel)), "the classic row keeps its tint");
}

#[test]
fn material_tabs_have_a_short_round_indicator_and_a_tonal_segmented_bar_and_the_classic_tabs_are_as_before() {
    let (light, classic) = (flavour("material-light"), Look::default());
    let tabs = |look: &Look| picture(look, none(), &mut |c, l, m| {
        let mut t = TabStrip::tabs(100, &["One", "Two", "Three"]);
        t.set_selected(1);
        t.draw(c, &l.theme, m, Rect::new(10.0, 10.0, 400.0, 60.0));
    });
    let (m, c) = (tabs(&light), tabs(&classic));
    let accent_bars = |d: &DisplayList, th: &iyakki_uikit::theme::Theme| -> Vec<Rect> {
        d.ops.iter().filter_map(|o| match o {
            Op::RoundRect(r, _, col) | Op::Rect(r, col) if *col == th.accent && r.h < 8.0 => Some(*r),
            _ => None,
        }).collect()
    };
    let (mb, cb) = (accent_bars(&m, &light.theme), accent_bars(&c, &classic.theme));
    assert_eq!((mb.len(), cb.len()), (1, 1));
    assert!(m.ops.iter().any(|o| matches!(o, Op::RoundRect(r, _, col) if *col == light.theme.accent && r.h < 8.0)), "a round indicator");
    assert!(mb[0].w < cb[0].w, "the indicator is as wide as the label, the classic rule as the whole tab: {} {}", mb[0].w, cb[0].w);
    // the segmented bar: an outline and a tonal chosen segment, where the classic one fills the chosen segment with the accent
    let seg = |look: &Look| picture(look, none(), &mut |c, l, m| {
        let mut t = TabStrip::segmented(100, &["One", "Two", "Three"]);
        t.set_selected(0);
        t.draw(c, &l.theme, m, Rect::new(10.0, 10.0, 400.0, 60.0));
    });
    let (sm, sc) = (seg(&light), seg(&classic));
    assert!(sm.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, col) if *col == light.theme.card_sel)), "tonal chosen segment");
    assert!(!sm.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, col) if *col == light.theme.accent)), "not an accent fill");
    assert!(sc.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, col) if *col == classic.theme.accent)), "the classic bar fills with the accent");
}

fn button_pic(look: &Look, p: PointerState, spec: ButtonSpec) -> DisplayList {
    picture(look, p, &mut |c, l, m| {
        widgets::button_with(c, &l.theme, m, Rect::new(20.0, 20.0, 160.0, 40.0), &spec);
    })
}

fn veils(d: &DisplayList, ink: [u8; 4]) -> Vec<(Rect, u8)> {
    d.ops.iter().filter_map(|o| if let Op::RoundRect(r, _, c) = o { (c[..3] == ink[..3] && c[3] < 60 && c[3] > 0).then_some((*r, c[3])) } else { None }).collect()
}

#[test]
fn a_button_gets_the_hover_layer_under_the_pointer_and_nothing_without_it_and_the_classic_skin_never() {
    for k in MATERIAL_FLAVOURS {
        let look = flavour(k);
        let ink = look.theme.accent; // a text button's label and layer are the accent
        let rest = button_pic(&look, none(), ButtonSpec::new("Cancel", 7, false));
        let hot = button_pic(&look, PointerState { hover: Some(7), ..none() }, ButtonSpec::new("Cancel", 7, false));
        let other = button_pic(&look, PointerState { hover: Some(8), ..none() }, ButtonSpec::new("Cancel", 7, false));
        assert!(veils(&rest, ink).is_empty(), "{k}: no veil at rest");
        assert_eq!(rest, other, "{k}: the pointer over another control changes nothing");
        let v = veils(&hot, ink);
        assert_eq!(v.len(), 1, "{k}: {v:?}");
        assert_eq!(v[0].1, 20, "{k}: 8 percent of 255");
        assert_eq!(v[0].0, Rect::new(20.0, 20.0, 160.0, 40.0), "{k}: it covers the button");
        let off = button_pic(&look, PointerState { hover: Some(7), ..none() }, ButtonSpec { enabled: false, ..ButtonSpec::new("Cancel", 7, false) });
        assert!(veils(&off, ink).is_empty(), "{k}: a disabled button has no layer");
    }
    let classic = Look::default();
    let rest = button_pic(&classic, none(), ButtonSpec::new("Cancel", 7, false));
    let hot = button_pic(&classic, PointerState { hover: Some(7), pressed: Some(7), press_at: Some((30.0, 30.0)), press_ms: 0, now_ms: 50, hover_ms: None, ..PointerState::default() }, ButtonSpec::new("Cancel", 7, false));
    assert_eq!(rest, hot, "the classic skin draws exactly what it drew, whatever the pointer does");
}

#[test]
fn a_press_grows_a_ripple_from_the_point_of_the_press_over_the_host_clock_and_stops_with_reduced_motion_and_in_high_contrast() {
    let look = flavour("material-light");
    let ink = look.theme.accent;
    let spec = || ButtonSpec::new("Cancel", 7, false);
    let at = |now: u64| PointerState { hover: Some(7), pressed: Some(7), press_at: Some((30.0, 40.0)), press_ms: 1000, now_ms: now, hover_ms: None, ..PointerState::default() };
    // the ripple is the veil at the press strength (30); the hover veil under it (20) always covers the whole button
    let area = |d: &DisplayList| veils(d, ink).into_iter().filter(|(_, a)| *a == 30).map(|(r, _)| r.w * r.h).fold(0.0, f32::max);
    let full = 160.0 * 40.0;
    let (start, mid, end) = (button_pic(&look, at(1000), spec()), button_pic(&look, at(1100), spec()), button_pic(&look, at(5000), spec()));
    assert!(area(&start) < area(&mid) && area(&mid) < area(&end), "{} {} {}", area(&start), area(&mid), area(&end));
    assert!((area(&end) - full).abs() < 1.0, "the ripple ends covering the button");
    assert!(area(&start) < full * 0.2, "it starts small");
    // the ripple begins where the press was, and stays inside the button
    let small = veils(&start, ink).into_iter().filter(|(_, a)| *a == 30).min_by(|a, b| (a.0.w * a.0.h).total_cmp(&(b.0.w * b.0.h))).unwrap().0;
    assert!(small.x <= 30.0 && small.right() >= 30.0 && small.x >= 20.0 && small.right() <= 180.0, "{small:?}");
    let strongest = veils(&start, ink).iter().map(|v| v.1).max().unwrap();
    assert_eq!(strongest, 30, "the press layer is 12 percent");
    // reduced motion: whole at once
    let mut reduced = look.clone();
    reduced.motion = Motion::Reduced;
    let r0 = button_pic(&reduced, at(1000), spec());
    assert!((area(&r0) - full).abs() < 1.0, "no growth with reduced motion");
    // High contrast: no layer, no ripple
    let hc = iyakki_uikit::theme::ThemeId::HighContrast;
    let mut high = flavour("material-light");
    high.theme = *hc.theme();
    let h0 = button_pic(&high, at(1200), spec());
    assert!(veils(&h0, high.theme.accent).is_empty() && veils(&h0, high.theme.text).is_empty(), "nothing in High contrast");
}

#[test]
fn a_row_a_field_a_form_row_and_a_menu_item_take_the_layer_too() {
    let look = flavour("material-light");
    let hot = |a: u32| PointerState { hover: Some(a), ..none() };
    let row = |p: PointerState| picture(&look, p, &mut |c, l, m| {
        widgets::row(c, &l.theme, m, Rect::new(10.0, 10.0, 300.0, 40.0), "A row", false, 5);
    });
    assert_eq!(veils(&row(hot(5)), look.theme.text).len(), 1);
    assert!(veils(&row(none()), look.theme.text).is_empty());
    let field = |p: PointerState| picture(&look, p, &mut |c, l, m| {
        widgets::field(c, &l.theme, m, Rect::new(10.0, 10.0, 300.0, 40.0), "Name", "", false, 6);
    });
    assert_eq!(veils(&field(hot(6)), look.theme.text).len(), 1);
    assert!(veils(&field(none()), look.theme.text).is_empty());
    // any part of a form row lifts the whole row
    let mut f = FormRows::new(500);
    f.set_rows(vec![FormRow::check("auto", "Update", true)]);
    let rest = draw_rows(&mut f, &look, none());
    let over = draw_rows(&mut f, &look, hot(500));
    assert!(over.ops.len() > rest.ops.len());
    assert_eq!(veils(&over, look.theme.text).len(), 1);
    // the keyboard on a control gives it the focus layer: 12 percent
    let focused = picture(&look, none(), &mut |c, l, m| {
        widgets::state_layer(c, &l.theme, m, Rect::new(0.0, 0.0, 50.0, 30.0), 6.0, 1, l.theme.text, true);
    });
    assert_eq!(veils(&focused, look.theme.text), vec![(Rect::new(0.0, 0.0, 50.0, 30.0), 30)]);
}

#[test]
fn a_tab_takes_the_hover_layer_and_the_stripe_follows_the_chosen_tab() {
    let look = flavour("material-dark");
    let strip = |p: PointerState| picture(&look, p, &mut |c, l, m| {
        let mut t = TabStrip::tabs(100, &["One", "Two"]);
        t.set_selected(0);
        t.draw(c, &l.theme, m, Rect::new(10.0, 10.0, 300.0, 50.0));
    });
    assert!(veils(&strip(none()), look.theme.text).is_empty());
    let over = strip(PointerState { hover: Some(101), ..none() });
    assert_eq!(veils(&over, look.theme.text).len(), 1, "the tab under the pointer, not the chosen one");
}

#[test]
fn a_skin_with_layers_makes_the_host_want_the_pointer_moves_and_the_host_tells_the_widgets_what_is_pressed() {
    struct Pad;
    impl crate::app::UiApp for Pad {
        fn id(&self) -> &'static str {
            "pad"
        }
        fn title(&self) -> String {
            "Pad".into()
        }
        fn event(&mut self, _: &crate::event::UiEvent, _: &mut crate::cx::UiCx) -> crate::app::Flow {
            crate::app::Flow::Stay
        }
        fn view(&mut self, c: &mut dyn Canvas, _: &crate::cx::UiCx) {
            c.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(2, "First", Role::Button));
        }
    }
    let host = |look: Look| {
        let mut h = Host::new(Pad, look, Arrangement::single(400, 200), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
        h.record();
        h
    };
    assert!(!host(Look::default()).wants_hover(), "the classic skin: no moves wanted");
    let mut h = host(flavour("material-light"));
    assert!(h.wants_hover(), "the Material skin draws a hover on every control");
    h.tick(500);
    h.mouse(20.0, 20.0, Phase::Down, 500);
    let hv = h.hover();
    assert_eq!((hv.action, hv.pressed, hv.pressed_at, hv.pressed_ms), (Some(2), Some(2), Some((20.0, 20.0)), 500));
    h.mouse(20.0, 20.0, Phase::Up, 600);
    assert_eq!(h.hover().pressed, None, "the lift ends the press");
    assert_eq!(h.hover().action, Some(2));
}

// F-SDK-813, test-phase 2026-12-04 (lane test-sdk3): the contrast test the row listed as not written. In every shipped Material flavour (light and dark) the
// ON switch's filled track and the switch's knob are told apart from the ground, and the accent of the tab indicator reads on the panel (3:1, the
// WCAG number for a control that is not text).
#[test]
fn the_material_switch_and_tab_indicator_read_against_the_ground_in_every_flavour() {
    for k in MATERIAL_FLAVOURS {
        let look = flavour(k);
        let th = look.theme;
        let mut f = switch_rows(true);
        let on = draw_rows(&mut f, &look, none());
        let fills: Vec<[u8; 4]> = on.ops.iter().filter_map(|o| if let Op::RoundRect(_, _, c) = o { Some(*c) } else { None }).collect();
        assert!(!fills.is_empty(), "{k}: the switch is drawn");
        let best = fills.iter().map(|c| iyakki_uikit::fx::contrast(*c, th.card).max(iyakki_uikit::fx::contrast(*c, th.panel))).fold(0.0f32, f32::max);
        assert!(best >= 3.0, "{k}: a shape of the ON switch reads at 3:1 against the card or the panel, best {best}");
        let mut off = switch_rows(false);
        let off_d = draw_rows(&mut off, &look, none());
        assert_ne!(on, off_d, "{k}: ON and OFF are drawn differently");
        assert!(iyakki_uikit::fx::contrast(th.accent, th.panel) >= 3.0, "{k}: the accent that draws the tab indicator reads on the panel: {}", iyakki_uikit::fx::contrast(th.accent, th.panel));
    }
}
