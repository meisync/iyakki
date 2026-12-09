//! F-SDK-811: the Material-style dialog: the variants (alert, confirm, simple list-choice, form, full screen), the weights of the buttons, the tokens
//! (radius, shadow, scrim, the width below which a full-screen dialog fills the pane), the keys (Esc, Enter, Tab ring), the scrim, the transition and
//! its two switches (reduced motion, High contrast), and the old API as a thin wrapper. Sizes: 360x740, 1280x800 and 1920x1080 at text 1x and 3x.

use crate::canvas::Role;
use crate::dialogparts::{Footer, FooterButton, FooterRole};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::{Elevation, Look, Motion, Shape};
use crate::modal::{Dialog, DialogEvent, DialogSize, MAX_CHOICES};
use crate::modalform::ModalForm;
use crate::size::Metrics;
use crate::skin::Skin;
use crate::theme::Theme;
use crate::tokens::Tokens;
use crate::widgetcheck_tests::*;
use crate::widgets::ButtonVariant;

const B: u32 = 900;
const SIZES3: [(f32, f32, bool); 3] = [(360.0, 740.0, true), (1280.0, 800.0, false), (1920.0, 1080.0, false)];

fn ans(id: &str) -> DialogEvent {
    DialogEvent::Answer(id.into())
}

fn draw(d: &Dialog, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| d.draw(c, th, m, r))
}

/// Draw with the tokens and skin of a Look.
fn draw_look(d: &Dialog, look: &Look, w: f32, h: f32) -> DisplayList {
    let m = Metrics::new(w, h, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look));
    let mut c = ListCanvas::new(w, h);
    d.draw(&mut c, &look.theme, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn th() -> Theme {
    Look::default().theme
}

fn fills(dl: &DisplayList, col: [u8; 4]) -> usize {
    dl.ops.iter().filter(|o| matches!(o, Op::RoundRect(_, _, c) if *c == col)).count()
}

fn has_layer(dl: &DisplayList) -> bool {
    dl.ops.iter().any(|o| matches!(o, Op::PushLayer(_)))
}

fn variants() -> Vec<(&'static str, Dialog)> {
    let long = "A long supporting text that goes on for a while so that it has to wrap over several lines and, at the largest text size, scroll. ".repeat(6);
    let f = ModalForm::new(0, "x").text("Name", "", "").required();
    vec![
        ("alert", Dialog::alert(B, "bell", "Disk is full", "Free some space first.")),
        ("ask", Dialog::ask(B, "Discard draft?", "Your changes are lost.", "Discard", false)),
        ("ask_danger", Dialog::ask(B, "Delete the backup?", &long, "Delete", true)),
        ("choose", Dialog::choose(B, "Sound card", &["Built-in", "USB headset", "HDMI"])),
        ("form", Dialog::with_footer(B, "Rename", Footer::SaveCancel).form(f)),
        ("full", Dialog::with_footer(B, "Edit entry", Footer::SaveCancel).full_screen().text("Body")),
        ("old", Dialog::confirm(B, "Remove", "Remove this key?", "Remove", true)),
    ]
}

/// Every control has a name; every button is inside the pane and at least the smallest target high.
fn check_buttons(dl: &DisplayList, area: Rect, m: &Metrics, who: &str) {
    for (r, h) in hits(dl) {
        assert!(!h.name.trim().is_empty(), "{who}: unnamed control");
        if h.role == Role::Button && h.name != "Behind the dialog" {
            assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= area.w + 0.5 && r.bottom() <= area.h + 0.5, "{who}: {:?} outside {r:?}", h.name);
            assert!(r.h >= m.min_target() - 0.5, "{who}: {:?} only {} high", h.name, r.h);
        }
    }
}

#[test]
fn every_variant_stays_inside_the_pane_with_named_targets_at_three_sizes_and_text_1x_and_3x() {
    for (name, d) in variants() {
        for (w, h, touch) in SIZES3 {
            for scale in [1.0, 3.0] {
                let who = format!("{name} {w}x{h} text {scale}");
                let dl = draw(&d, w, h, touch, scale);
                let m = metrics(w, h, touch, scale);
                check_buttons(&dl, Rect::new(0.0, 0.0, w, h), &m, &who);
                let buttons = hits(&dl).into_iter().filter(|(_, h)| h.role == Role::Button && h.name != "Behind the dialog").count();
                assert!(buttons >= 1, "{who}: no button");
            }
        }
    }
}

#[test]
fn at_three_times_the_text_the_actions_wrap_and_never_overlap() {
    let d = Dialog::ask(B, "Delete the backup?", "Gone for good.", "Delete everything", true);
    let dl = draw(&d, 360.0, 740.0, true, 3.0);
    let m = metrics(360.0, 740.0, true, 3.0);
    let (cancel, _) = hit_named(&dl, "Cancel");
    let (del, _) = hit_named(&dl, "Delete everything");
    assert!(cancel.h >= m.control_h() - 0.5 && del.h >= m.control_h() - 0.5, "actions grow with the text");
    let overlap = cancel.x < del.right() && del.x < cancel.right() && cancel.y < del.bottom() && del.y < cancel.bottom();
    assert!(!overlap, "{cancel:?} {del:?}");
    assert!(del.y < cancel.y, "stacked, the main action is on top: {del:?} {cancel:?}");
    // at text 1x on a wide pane they sit in one row, the cancel left of the confirm, right aligned
    let wide = draw(&d, 1280.0, 800.0, false, 1.0);
    let (c1, _) = hit_named(&wide, "Cancel");
    let (d1, _) = hit_named(&wide, "Delete everything");
    assert!(c1.right() < d1.x && (c1.y - d1.y).abs() < 0.5, "cancel is left of the confirm in one row");
}

#[test]
fn esc_cancels_and_enter_confirms_the_default_action_in_every_variant() {
    let mut a = Dialog::alert(B, "bell", "Heads up", "Text");
    assert_eq!(a.key(UiKey::Enter), ans("ok"));
    assert_eq!(a.key(UiKey::Esc), ans("ok"), "an alert has only OK: Esc answers it");
    let mut q = Dialog::ask(B, "Save?", "Text", "Save", false);
    assert_eq!(q.key(UiKey::Enter), ans("confirm"));
    assert_eq!(q.key(UiKey::Esc), ans("cancel"));
    let mut dq = Dialog::ask(B, "Delete?", "Text", "Delete", true);
    assert_eq!(dq.focused(), 0, "a destructive confirm never starts as the default");
    assert_eq!(dq.key(UiKey::Enter), ans("cancel"));
    assert_eq!(dq.key(UiKey::Esc), ans("cancel"));
    let mut c = Dialog::choose(B, "Pick", &["A", "B", "C"]);
    assert_eq!(c.key(UiKey::Esc), ans("cancel"));
    let mut f = Dialog::with_footer(B, "Rename", Footer::SaveCancel).form(ModalForm::new(0, "x").text("Name", "", ""));
    assert_eq!(f.key(UiKey::Esc), ans("cancel"));
}

#[test]
fn tab_cycles_inside_the_dialog_and_every_key_is_swallowed() {
    let mut q = Dialog::ask(B, "Save?", "Text", "Save", false);
    let start = q.focused();
    let mut seen = vec![start];
    for _ in 0..2 {
        assert_eq!(q.key(UiKey::Tab), DialogEvent::None);
        seen.push(q.focused());
    }
    assert_eq!(seen, [1, 0, 1], "two buttons: Tab wraps round");
    assert_eq!(q.key_mod(UiKey::Tab, true), DialogEvent::None);
    assert_eq!(q.focused(), 0, "Shift+Tab goes back");
    for k in [UiKey::Char('x'), UiKey::F(5), UiKey::Backspace] {
        assert_eq!(q.key(k), DialogEvent::None, "{k:?} does not leave the dialog");
    }
    // a choice dialog: the list, then the buttons, then the list again
    let mut c = Dialog::choose(B, "Pick", &["A", "B", "C"]);
    let mut ring = Vec::new();
    for _ in 0..2 {
        ring.push(c.key(UiKey::Tab));
    }
    assert!(ring.iter().all(|e| *e == DialogEvent::None));
    assert_eq!(c.key(UiKey::Enter), ans("choice:0"), "two Tabs on list + Cancel come back to the list: Enter chooses the row");
    let mut c2 = Dialog::choose(B, "Pick", &["A", "B"]);
    c2.key(UiKey::Tab);
    assert_eq!(c2.key(UiKey::Enter), ans("cancel"), "one Tab is on Cancel");
    c2.key_mod(UiKey::Tab, true);
    assert_eq!(c2.key(UiKey::Down), DialogEvent::None);
    assert_eq!(c2.cursor(), 1);
    assert_eq!(c2.key(UiKey::Enter), ans("choice:1"));
    assert_eq!(c2.chosen(), Some(1));
    assert_eq!(Dialog::choice_of("choice:2"), Some(2));
    assert_eq!(Dialog::choice_of("cancel"), None);
}

#[test]
fn a_tap_on_the_scrim_cancels_unless_the_dialog_is_strict_and_the_old_ones_are_strict() {
    let mut q = Dialog::ask(B, "Save?", "Text", "Save", false);
    let dl = draw(&q, 800.0, 480.0, false, 1.0);
    let back = action_named(&dl, "Behind the dialog");
    assert_eq!(q.action(back), ans("cancel"));
    let mut s = Dialog::ask(B, "Save?", "Text", "Save", false).modal_strict();
    assert!(s.is_modal_strict());
    assert_eq!(s.action(back), DialogEvent::None);
    let mut old = Dialog::confirm(B, "Remove", "Sure?", "Remove", false);
    assert_eq!(old.action(back), DialogEvent::None, "the old constructors keep a stray tap harmless");
    let mut c = Dialog::choose(B, "Pick", &["A"]);
    assert_eq!(c.action(back), ans("cancel"));
    let mut alert = Dialog::alert(B, "bell", "Hi", "x");
    assert_eq!(alert.action(back), ans("ok"));
}

#[test]
fn the_buttons_are_text_tonal_and_filled_and_a_destructive_confirm_is_filled_with_the_error_colour() {
    let t = th();
    let ask = draw(&Dialog::ask(B, "Save?", "Text", "Save", false), 800.0, 480.0, false, 1.0);
    assert_eq!(fills(&ask, t.accent), 1, "the confirm is filled with the accent");
    assert_eq!(fills(&ask, t.button), 0, "cancel is a text button: no face");
    let danger = draw(&Dialog::ask(B, "Delete?", "Text", "Delete", true), 800.0, 480.0, false, 1.0);
    assert_eq!(fills(&danger, t.err), 1, "a destructive confirm uses the danger token");
    assert_eq!(fills(&danger, t.accent), 0);
    // a tonal middle action
    let d = Dialog::with_footer(B, "Three", Footer::Custom(vec![FooterButton::new("Later", "later", FooterRole::Secondary).with_variant(ButtonVariant::Tonal), FooterButton::new("Go", "go", FooterRole::Primary)]));
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert_eq!(fills(&dl, t.button), 1, "the tonal button sits on the button face");
    // a skin with its own button styles keeps them unless a weight is chosen
    let fut = FooterButton::new("OK", "ok", FooterRole::Primary);
    assert_eq!(fut.variant_in(&metrics(800.0, 480.0, false, 1.0)), Some(ButtonVariant::Filled));
    let m = metrics(800.0, 480.0, false, 1.0).with_skin(Skin::futuristic());
    assert_eq!(fut.variant_in(&m), None);
    assert_eq!(fut.clone().with_variant(ButtonVariant::Tonal).variant_in(&m), Some(ButtonVariant::Tonal));
}

#[test]
fn the_surface_takes_its_radius_and_shadow_from_the_skin_tokens_and_the_scrim_from_the_dialog_token() {
    let d = Dialog::ask(B, "Save?", "Text", "Save", false);
    let round = draw_look(&d, &{ let mut l = Look::default(); l.surface.shape = Shape::Round; l.surface.elevation = Elevation::High; l }, 800.0, 480.0);
    let sharp = draw_look(&d, &{ let mut l = Look::default(); l.surface.shape = Shape::Sharp; l.surface.elevation = Elevation::Flat; l }, 800.0, 480.0);
    let radius = |dl: &DisplayList| dl.ops.iter().filter_map(|o| if let Op::RoundRect(r, rad, _) = o { Some((r.w, *rad)) } else { None }).fold((0.0, 0.0), |a: (f32, f32), b| if b.0 > a.0 { b } else { a }).1;
    assert!(radius(&round) > radius(&sharp), "{} {}", radius(&round), radius(&sharp));
    let shadows = |dl: &DisplayList| dl.ops.iter().filter(|o| matches!(o, Op::Shadow(..))).count();
    assert!(shadows(&round) > 0 && shadows(&sharp) == 0, "elevation is the skin's");
    // the scrim strength is a token
    let mut skin = Skin::classic();
    skin.dialog.scrim_alpha = 90;
    let m = metrics(800.0, 480.0, false, 1.0).with_skin(skin);
    let mut c = ListCanvas::new(800.0, 480.0);
    d.draw(&mut c, &th(), &m, Rect::new(0.0, 0.0, 800.0, 480.0));
    let first = c.finish().ops.into_iter().find_map(|o| if let Op::Rect(_, col) = o { Some(col) } else { None }).unwrap();
    assert_eq!(first[3], 90);
}

#[test]
fn a_long_supporting_text_scrolls_with_a_divider_above_and_below_and_a_short_one_has_none() {
    let long = "Supporting words that go on and on. ".repeat(40);
    let rules = |dl: &DisplayList| dl.ops.iter().filter(|o| matches!(o, Op::Rect(r, c) if *c == th().border && r.h < 2.0 && r.w > 200.0)).count();
    let d = Dialog::ask(B, "Read this", &long, "OK", false);
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    let short = draw(&Dialog::ask(B, "Read this", "Short.", "OK", false), 800.0, 480.0, false, 1.0);
    assert!(d.body_scrolls(), "the body is taller than its window");
    assert_eq!(rules(&dl) - rules(&short), 2, "a rule above and a rule below the scrolling body");
    assert!(hit_named(&dl, "Cancel").0.bottom() <= 480.0, "the actions stay in view");
}

#[test]
fn an_alert_has_its_icon_on_top_and_the_headline_centred() {
    let a = draw(&Dialog::alert(B, "bell", "Disk is full", "Free some space."), 800.0, 480.0, false, 1.0);
    let plain = draw(&Dialog::with_footer(B, "Disk is full", Footer::Ok).text("Free some space."), 800.0, 480.0, false, 1.0);
    let paths = |dl: &DisplayList| dl.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count();
    assert!(paths(&a) > 0 && paths(&plain) == 0, "the icon is drawn");
    let title_xy = |dl: &DisplayList| dl.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } | Op::TextEx { x, y, text, .. } = o { if text == "Disk is full" { Some((*x, *y)) } else { None } } else { None }).unwrap();
    let (ax, ay) = title_xy(&a);
    let (px, py) = title_xy(&plain);
    assert!(ax > px, "centred: {ax} is further in than the left aligned {px}");
    assert!(ay > py, "the icon takes room above the headline");
}

#[test]
fn a_full_screen_dialog_fills_a_narrow_pane_and_is_an_ordinary_panel_on_a_wide_one() {
    let d = Dialog::with_footer(B, "Edit entry", Footer::SaveCancel).full_screen().text("Body");
    assert!(d.answer_ids().contains(&"save".to_string()));
    let narrow = draw(&d, 360.0, 740.0, true, 1.0);
    let panel = th().panel;
    let whole = |dl: &DisplayList, w: f32, h: f32| dl.ops.iter().any(|o| matches!(o, Op::Rect(r, c) if *c == panel && (r.w - w).abs() < 0.5 && (r.h - h).abs() < 0.5));
    assert!(whole(&narrow, 360.0, 740.0), "the whole pane");
    assert!(hit_named(&narrow, "Close").0.y < 40.0, "the close button is at the top");
    assert!(hit_named(&narrow, "Save").0.bottom() > 740.0 - 40.0);
    let wide = draw(&d, 1280.0, 800.0, false, 1.0);
    assert!(!whole(&wide, 1280.0, 800.0), "on a wide pane it is a panel in the middle");
    // the width is a token of the skin
    let mut skin = Skin::classic();
    skin.dialog.fullscreen_below = 2000.0;
    let m = metrics(1280.0, 800.0, false, 1.0).with_skin(skin);
    let mut c = ListCanvas::new(1280.0, 800.0);
    d.draw(&mut c, &th(), &m, Rect::new(0.0, 0.0, 1280.0, 800.0));
    assert!(whole(&c.finish(), 1280.0, 800.0));
    assert_eq!(DialogSize::Full, DialogSize::Full);
}

#[test]
fn the_choice_dialog_is_a_list_of_big_rows_that_answer_with_their_number() {
    let mut c = Dialog::choose(B, "Sound card", &["Built-in", "USB headset", "HDMI"]);
    assert_eq!(c.actions(), crate::modal::ACTIONS + 3);
    for (w, h, touch) in SIZES3 {
        let dl = draw(&c, w, h, touch, 1.0);
        let m = metrics(w, h, touch, 1.0);
        let (r, hit) = hit_named(&dl, "USB headset");
        assert_eq!(hit.role, Role::ListItem);
        assert!(r.h >= m.min_target() - 0.5, "{w}: {r:?}");
    }
    let dl = draw(&c, 800.0, 480.0, false, 1.0);
    let a = action_named(&dl, "HDMI");
    assert!(c.owns(a));
    assert_eq!(c.action(a), ans("choice:2"));
    assert_eq!(c.chosen(), Some(2));
    assert!(MAX_CHOICES >= 8);
    // the one a person last pointed at is marked for a screen reader
    let dl = draw(&c, 800.0, 480.0, false, 1.0);
    assert_eq!(hit_named(&dl, "HDMI").1.state & crate::canvas::Hit::SELECTED, crate::canvas::Hit::SELECTED);
}

#[test]
fn a_form_dialog_walks_its_fields_and_answers_save_or_cancel() {
    let f = ModalForm::new(0, "x").text("Name", "", "").required();
    let mut d = Dialog::with_footer(B, "Rename", Footer::SaveCancel).form(f);
    assert_eq!(d.key(UiKey::Enter), DialogEvent::None, "empty required field: stays open");
    d.text_in("abc");
    assert_eq!(d.key(UiKey::Enter), ans("save"));
    assert_eq!(d.form_ref().unwrap().value(0), "abc");
    for (w, h, touch) in SIZES3 {
        let dl = draw(&d, w, h, touch, 3.0);
        check_buttons(&dl, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, 3.0), "form");
    }
}

fn m_with(look: &Look) -> Metrics {
    Metrics::new(800.0, 480.0, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look))
}

#[test]
fn the_entry_grows_and_fades_from_the_hosts_clock_and_a_dialog_never_ticked_is_whole() {
    let m = m_with(&Look::default());
    let mut d = Dialog::ask(B, "Save?", "Text", "Save", false);
    assert_eq!(d.visible(&m), 1.0, "never ticked: shown whole");
    let whole = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(!has_layer(&whole));
    d.tick(1000);
    assert_eq!(d.visible(&m), 0.0, "the first tick starts the entry");
    d.tick(1100);
    let mid = d.visible(&m);
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(has_layer(&dl), "the surface fades in");
    assert!(hits(&dl).iter().all(|(_, h)| h.name == "Behind the dialog"), "only the scrim takes taps while it moves");
    d.tick(1400);
    assert_eq!(d.visible(&m), 1.0);
    let done = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(!has_layer(&done) && hit_named(&done, "Save").1.action > 0);
    // the exit
    d.dismiss(2000);
    assert!(d.is_closing() && !d.is_closed(&m));
    assert_eq!(d.key(UiKey::Enter), DialogEvent::None, "a closing dialog takes no answer");
    d.tick(2050);
    assert!(d.visible(&m) < 1.0 && !d.is_closed(&m));
    d.tick(2500);
    assert!(d.is_closed(&m));
}

#[test]
fn reduced_motion_and_the_high_contrast_theme_have_no_transition() {
    let mut reduced = Look::default();
    reduced.motion = Motion::Reduced;
    let hc = Look { theme: *crate::theme::ThemeId::HighContrast.theme(), ..Look::default() };
    for look in [reduced, hc] {
        let m = m_with(&look);
        let d = Dialog::ask(B, "Save?", "Text", "Save", false);
        d.tick(1000);
        assert_eq!(d.visible(&m), 1.0, "shown whole on the first tick");
        d.dismiss(1010);
        assert!(d.is_closed(&m), "gone at once");
    }
}

#[test]
fn the_old_api_is_a_thin_wrapper_that_answers_as_before() {
    let mut d = Dialog::new(B, "Pick", "One of three", &["A", "B", "C"]);
    assert_eq!(d.buttons(), ["A", "B", "C"]);
    assert_eq!(d.focused(), 2);
    assert_eq!(d.key(UiKey::Enter), DialogEvent::Button(2));
    assert_eq!(d.key(UiKey::Esc), DialogEvent::Cancel);
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert_eq!(d.action(action_named(&dl, "B")), DialogEvent::Button(1));
    // it is the same panel: a long message scrolls instead of being cut
    let long = Dialog::notice(B, "Long", &"words and more words ".repeat(80));
    let dl = draw(&long, 800.0, 480.0, false, 1.0);
    assert!(long.body_scrolls());
    assert!(!dl.texts().iter().any(|t| t.ends_with('\u{2026}')), "no ellipsis cut");
    let mut n = Dialog::notice(B, "Saved", "Done");
    assert_eq!(n.key(UiKey::Enter), DialogEvent::Button(0));
    assert_eq!(n.key(UiKey::Esc), DialogEvent::Cancel);
}

fn has_text(dl: &DisplayList, t: &str) -> bool {
    dl.ops.iter().any(|o| matches!(o, Op::Text { text, .. } | Op::TextEx { text, .. } if text == t))
}

/// F-SDK-811 (lane sdk-text 2026-12-05): the content comes with the surface, fading in over the last half of the entry and out over the first half of
/// the exit; the controls stay out of it, so only the scrim takes taps while the dialog moves.
#[test]
fn the_content_fades_in_over_the_last_half_of_the_entry_and_out_over_the_first_half_of_the_exit() {
    let m = m_with(&Look::default());
    let d = Dialog::ask(B, "Save the file?", "Text", "Save", false);
    d.tick(1000);
    let mut early = None;
    let mut late = None;
    for t in (1000..1400).step_by(5) {
        d.tick(t);
        let v = d.visible(&m);
        if v > 0.05 && v < 0.4 && early.is_none() {
            early = Some(t);
        }
        if v > 0.7 && v < 0.95 && late.is_none() {
            late = Some(t);
        }
    }
    d.tick(early.expect("a time with the surface under half grown"));
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(has_layer(&dl) && !has_text(&dl, "Save the file?"), "the first half shows the surface alone");
    d.tick(late.expect("a time with the surface over half grown"));
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(has_text(&dl, "Save the file?"), "the second half shows the words as well");
    let layers: Vec<f32> = dl.ops.iter().filter_map(|o| if let Op::PushLayer(a) = o { Some(*a) } else { None }).collect();
    assert!(layers.len() >= 2 && layers.iter().all(|a| *a > 0.0 && *a < 1.0), "the surface and the content are each on a layer that is not whole yet: {layers:?}");
    assert!(hits(&dl).iter().all(|(_, h)| h.name == "Behind the dialog"), "no control takes a tap while it moves: {:?}", hits(&dl).iter().map(|(_, h)| h.name.clone()).collect::<Vec<_>>());
    // whole again: the old frame, no layer and the controls are there
    d.tick(3000);
    let done = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(!has_layer(&done) && has_text(&done, "Save the file?") && hit_named(&done, "Save").1.action > 0);
    // the exit mirrors it: the words are still there at the start of it and gone before the surface is
    d.dismiss(5000);
    d.tick(5010);
    assert!(has_text(&draw(&d, 800.0, 480.0, false, 1.0), "Save the file?"), "at the start of the exit the words are still shown");
    d.tick(5400);
    assert!(d.is_closed(&m));
}

#[test]
fn a_card_that_is_only_finishing_its_exit_draws_the_same_and_takes_no_tap() {
    let m = m_with(&Look::default());
    let mut d = Dialog::ask(B, "Save?", "Text", "Save", false);
    d.tick(1000);
    d.tick(1400);
    d.dismiss(2000);
    d.tick(2050);
    assert!(d.is_closing() && !d.is_closed(&m));
    let draw_exit = |closing: bool| {
        let mut c = ListCanvas::new(800.0, 480.0);
        let th = th();
        if closing {
            d.draw_closing(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 480.0));
        } else {
            d.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 480.0));
        }
        c.finish()
    };
    let (plain, exit) = (draw_exit(false), draw_exit(true));
    assert!(!hits(&plain).is_empty(), "the ordinary draw still registers the scrim and the buttons");
    assert!(hits(&exit).is_empty(), "the exit registers no hit: the page under it takes taps again");
    let shapes = |dl: &DisplayList| dl.ops.iter().filter(|o| !matches!(o, Op::Hit(..))).count();
    assert_eq!(shapes(&plain), shapes(&exit), "the exit looks the same");
    assert_eq!(exit.texts(), plain.texts());
}
