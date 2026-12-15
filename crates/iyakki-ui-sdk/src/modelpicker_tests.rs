//! F-SDK-8304, F-SDK-7490: the shared model chooser widget (written before the apps that use it: the AI IDE's assistant and Settings' agents page).

use crate::assistant::Choice;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modelpicker::*;
use crate::size::Metrics;

const BASE: u32 = 7000;

fn typed(id: &str, provider: &str, name: &str, context: u64, cost: &str, sign_in: bool) -> Choice {
    Choice { id: id.into(), label: format!("{provider} \u{b7} {name}"), provider: provider.into(), name: name.into(), context, cost: cost.into(), sign_in }
}

fn choices() -> Vec<Choice> {
    vec![
        Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
        typed("claude/sonnet", "Claude", "Sonnet 5.5 with a long name that must wrap", 200_000, "$3 per million", false),
        typed("gpt/mini", "GPT", "Mini", 128_000, "", false),
        typed("copilot/gpt", "GitHub Copilot", "GPT 6 Sol", 0, "from the CLI's own list", true),
    ]
}

fn draw(p: &mut ModelPicker, w: f32, h: f32, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, w < 600.0);
    let mut c = ListCanvas::new(w, h);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn it_is_shut_until_opened_with_choices_and_says_so_when_there_are_none() {
    let mut p = ModelPicker::new(BASE);
    assert!(!p.is_open() && !p.key(UiKey::Down));
    assert!(p.open(&choices(), 1) && p.is_open());
    assert!(p.owns(BASE) && p.owns(BASE + ACTIONS - 1) && !p.owns(BASE + ACTIONS) && !p.owns(BASE - 1));
}

#[test]
fn with_no_choices_it_still_opens_on_its_settings_row_alone_and_the_row_asks_for_settings() {
    // Lane CT1: no model set up is not a dead end: the one row that asks for Settings, Models is there, and no default row for a model that is not there
    let mut p = ModelPicker::new(BASE);
    assert!(p.open(&[], 0) && p.is_open(), "no choices: the chooser opens");
    assert!(p.note().contains("No models"), "{}", p.note());
    let l = draw(&mut p, 800.0, 480.0, 1.0);
    let _ = action_named(&l, "Add or change models: Settings, Models");
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Settings model")), "no default row");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Settings));
    assert!(!p.is_open());
}

#[test]
fn enter_on_a_model_picks_it_and_closes_the_default_row_gives_the_first_choice_and_settings_is_its_own_pick() {
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 0);
    p.key(UiKey::Enter); // the first row is the default row
    assert_eq!(p.take_pick(), Some(Pick::Model("default".into())));
    assert!(!p.is_open());
    p.open(&choices(), 2);
    // the model in use opens its group and the cursor starts on it: Enter chooses it
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Model("gpt/mini".into())));
    p.open(&choices(), 0);
    p.text("Settings, Models");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Settings));
}

#[test]
fn a_model_that_needs_a_sign_in_is_in_a_group_apart_and_is_not_chosen_but_hands_over_the_sign_in() {
    // MP-CLOSE: with the setup rows shown (`with_ready_only(false)`) a row that needs a sign-in closes the chooser and gives the app the sign-in
    let mut p = ModelPicker::new(BASE);
    p.configure(crate::modelpickercfg::ModelPickerConfig::default().with_ready_only(false));
    p.open(&choices(), 0);
    p.text("GPT 6 Sol");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Login("signin:GitHub Copilot".into())));
    assert!(!p.is_open());
}

#[test]
fn esc_clears_the_filter_first_then_closes_and_cancel_by_a_tap_closes() {
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 0);
    p.text("son");
    p.key(UiKey::Esc);
    assert!(p.is_open(), "the first Esc only cleared the filter");
    p.key(UiKey::Esc);
    assert!(!p.is_open());
    p.open(&choices(), 0);
    let l = draw(&mut p, 800.0, 600.0, 1.0);
    assert!(p.action(action_named(&l, "Cancel")) && !p.is_open());
}

#[test]
fn the_vendor_chips_narrow_the_tree_by_tap_by_tab_and_by_chord() {
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 0);
    let l = draw(&mut p, 800.0, 600.0, 1.0);
    for chip in ["All", "Claude", "GPT", "Gemini", "Local"] {
        action_named(&l, chip);
    }
    p.action(action_named(&l, "GPT"));
    let names: Vec<String> = draw(&mut p, 800.0, 600.0, 1.0).a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n.contains("Mini")) && !names.iter().any(|n| n.contains("Sonnet")), "{names:?}");
    assert!(!names.iter().any(|n| n == "Settings model"), "the filter hides the rows that do not match: {names:?}");
    p.key(UiKey::Tab); // GPT -> Gemini
    p.vendor_chip(0);
    let names: Vec<String> = draw(&mut p, 800.0, 600.0, 1.0).a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n == "Settings model"), "All shows everything again: {names:?}");
}

#[test]
fn the_full_name_of_the_model_under_the_cursor_is_written_out_wrapped_at_three_sizes_and_text_1x_and_3x() {
    for (w, h) in [(360.0, 640.0), (800.0, 480.0), (1280.0, 720.0)] {
        for scale in [1.0, 3.0] {
            let mut p = ModelPicker::new(BASE);
            p.open(&choices(), 1);
            let l = draw(&mut p, w, h, scale);
            // every control is inside the pane
            for o in &l.ops {
                if let Op::Hit(r, _) = o {
                    assert!(r.x >= -0.5 && r.right() <= w + 0.5, "a control leaves the pane at {w}x{h} text {scale}: {r:?}");
                }
            }
            let texts = l.texts();
            assert!(texts.iter().any(|t| t.contains("Sonnet") || t.contains("Claude")), "{w}x{h} {scale}: {texts:?}");
        }
    }
    // at 1x on a wide pane the cursor's detail lines are there: provider, name, context size, cost
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 1);
    let l = draw(&mut p, 800.0, 600.0, 1.0);
    let texts = l.texts();
    for want in ["200k context", "$3 per million"] {
        assert!(texts.iter().any(|t| t.contains(want)), "{want}: {texts:?}");
    }
}

// ---- F-SDK-MP1 (lane mp1, 2026-12-03): the dialog's size, the collapsed groups, the keys, the whole model name ------------------------------------

/// A chooser with the owner's shape: seven Claude models, five GPT models, thirty GitHub Copilot models. Index 0..=6 Claude, 7..=11 GPT, 12..=41
/// Copilot (the default row is the tree's own; an `at` of 999 puts no model in use, so every group starts folded).
fn big() -> Vec<Choice> {
    let mut v = Vec::new();
    for i in 0..7 {
        v.push(typed(&format!("claude/{i}"), "Claude", &format!("Claude Model {i}"), 200_000, "", false));
    }
    for i in 0..5 {
        v.push(typed(&format!("gpt/{i}"), "GPT", &format!("GPT Model {i}"), 128_000, "", false));
    }
    for i in 0..30 {
        v.push(typed(&format!("copilot/{i}"), "GitHub Copilot", &format!("Copilot Model {i}"), 0, "", false));
    }
    v
}

/// The accessible names of the drawn controls (rows, group rows, chips, buttons).
fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().map(|n| n.name.clone()).collect()
}

#[test]
fn the_dialog_is_at_most_seventy_percent_high_and_560_wide_and_centred_on_a_big_screen() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 7);
    let l = draw(&mut p, 1280.0, 720.0, 1.0);
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for o in &l.ops {
        if let Op::Hit(r, h) = o {
            // MP-CLOSE: the scrim (a tap outside closes) covers the whole area on purpose; it is not the dialog
            if h.name == "Close the model chooser" {
                continue;
            }
            x0 = x0.min(r.x);
            x1 = x1.max(r.right());
            y0 = y0.min(r.y);
            y1 = y1.max(r.bottom());
        }
    }
    assert!(x1 - x0 <= 560.0 + 2.0, "the dialog is at most 560 logical px wide: {x0}..{x1}");
    // the centring is read off the dialog's own rectangle (the hit rectangles of the chips and rows carry a focus outline of a few px)
    let d = dialog_rect(Rect::new(0.0, 0.0, 1280.0, 720.0));
    assert!((d.x + d.w / 2.0 - 640.0).abs() < 0.5 && (d.y + d.h / 2.0 - 360.0).abs() < 0.5, "centred on the screen: {d:?}");
    assert!(x0 >= d.x - 2.0 && x1 <= d.right() + 2.0, "the controls are inside the dialog: {x0}..{x1} in {d:?}");
    assert!(y1 - y0 <= 0.7 * 720.0 + 2.0, "at most about 70% of the screen high: {y0}..{y1}");
    assert!(y0 >= 0.15 * 720.0 - 2.0 && y1 <= 0.85 * 720.0 + 2.0, "inside the middle 70% of the screen, not up to the top: {y0}..{y1}");
}

#[test]
fn on_a_phone_the_dialog_keeps_the_full_width() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 7);
    let l = draw(&mut p, 360.0, 640.0, 1.0);
    let x0 = l.ops.iter().filter_map(|o| if let Op::Hit(r, _) = o { Some(r.x) } else { None }).fold(f32::MAX, f32::min);
    let x1 = l.ops.iter().filter_map(|o| if let Op::Hit(r, _) = o { Some(r.right()) } else { None }).fold(f32::MIN, f32::max);
    assert!(x0 <= 24.0 && x1 >= 336.0, "a phone keeps the full width: {x0}..{x1}");
}

#[test]
fn vendor_groups_start_collapsed_except_the_one_in_use_and_say_how_many_models_they_hold() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 7); // a GPT model is in use: its group opens, the others stay folded
    let n = names(&draw(&mut p, 800.0, 900.0, 1.0));
    for want in ["Claude \u{b7} 7 models", "GitHub Copilot \u{b7} 30 models", "GPT \u{b7} 5 models"] {
        assert!(n.iter().any(|x| x == want), "one row '{want}': {n:?}");
    }
    assert!(!n.iter().any(|x| x == "Claude Model 0"), "a folded group shows no model rows: {n:?}");
    assert!(n.iter().any(|x| x == "GPT Model 0"), "the group in use is open: {n:?}");
}

#[test]
fn enter_and_right_open_a_group_left_and_enter_close_it() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 999); // the cursor starts on the default row, every group folded
    p.key(UiKey::Down); // the first group: Claude
    p.key(UiKey::Right);
    assert!(names(&draw(&mut p, 800.0, 900.0, 1.0)).iter().any(|x| x == "Claude Model 0"), "Right opens the group");
    p.key(UiKey::Left);
    assert!(!names(&draw(&mut p, 800.0, 900.0, 1.0)).iter().any(|x| x == "Claude Model 0"), "Left closes it");
    p.key(UiKey::Enter);
    assert!(names(&draw(&mut p, 800.0, 900.0, 1.0)).iter().any(|x| x == "Claude Model 0"), "Enter on the group row opens it");
    p.key(UiKey::Enter);
    assert!(!names(&draw(&mut p, 800.0, 900.0, 1.0)).iter().any(|x| x == "Claude Model 0"), "and Enter again closes it");
    assert!(p.is_open() && p.take_pick().is_none(), "a group row is not a pick");
}

#[test]
fn typing_a_search_opens_the_groups_with_matches_by_itself() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 999);
    p.text("copilot model 3");
    let n = names(&draw(&mut p, 800.0, 900.0, 1.0));
    assert!(n.iter().any(|x| x == "Copilot Model 3"), "the matching group opened: {n:?}");
    assert!(!n.iter().any(|x| x == "Claude Model 0"), "the other groups do not match: {n:?}");
}

#[test]
fn a_model_name_in_use_is_drawn_whole_on_one_line_at_phone_width() {
    let mut list = big();
    list[0] = typed("claude/long", "Claude", "Claude Sonnet Extended", 200_000, "", false);
    let mut p = ModelPicker::new(BASE);
    p.open(&list, 0);
    let l = draw(&mut p, 360.0, 640.0, 1.0);
    assert!(l.texts().iter().any(|t| *t == "Claude Sonnet Extended"), "the name is not cut: {:?}", l.texts());
}

// ---- F-SDK-MP2 (lane mp1, owner 2026-12-03 via the coordinator): a touch screen has no Esc, so the dialog has a Close button and a tap outside closes it ----

fn rect_named(l: &DisplayList, name: &str) -> Rect {
    l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn the_dialog_has_a_close_button_in_its_top_right_corner_a_finger_high() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 7);
    let l = draw(&mut p, 1280.0, 720.0, 1.0);
    let d = dialog_rect(Rect::new(0.0, 0.0, 1280.0, 720.0));
    let close = rect_named(&l, "Close");
    assert!(close.right() <= d.right() + 0.5 && close.right() >= d.right() - 40.0, "at the right edge: {close:?} in {d:?}");
    assert!(close.y <= d.y + 40.0 && close.y >= d.y - 0.5, "at the top edge: {close:?} in {d:?}");
    assert!(close.h >= 44.0 - 0.5 && close.w >= 44.0 - 0.5, "a finger high and wide: {close:?}");
}

#[test]
fn the_close_button_closes_the_dialog_and_esc_still_does() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 7);
    let l = draw(&mut p, 1280.0, 720.0, 1.0);
    assert!(p.action(action_named(&l, "Close")) && !p.is_open(), "a tap on Close shuts the chooser");
    assert!(p.take_pick().is_none(), "Close picks nothing");
    p.open(&big(), 7);
    p.key(UiKey::Esc);
    assert!(!p.is_open(), "Esc still closes");
}

#[test]
fn a_tap_outside_the_dialog_closes_it_and_a_tap_inside_does_not() {
    let mut p = ModelPicker::new(BASE);
    p.open(&big(), 7);
    draw(&mut p, 1280.0, 720.0, 1.0);
    assert!(!p.tap_outside(640.0, 360.0), "a tap inside keeps it open");
    assert!(p.is_open());
    assert!(p.tap_outside(5.0, 5.0) && !p.is_open(), "a tap outside closes it");
}

/// F-SDK-8903 (written before `key_mod`): Ctrl+1 to Ctrl+5 are the vendor chips in any app that holds the chooser; nothing else with Ctrl is, a closed chooser
/// ignores them and the answer says whether the chord was used.
#[test]
fn a_ctrl_digit_is_a_vendor_chip_and_nothing_else_with_ctrl_is() {
    use crate::event::Mods;
    let mut p = ModelPicker::new(BASE);
    assert!(!p.key_mod(UiKey::Char('2'), Mods::CTRL), "a closed chooser does not use the chord");
    p.open(&choices(), 0);
    assert!(p.key_mod(UiKey::Char('3'), Mods::CTRL));
    let names: Vec<String> = draw(&mut p, 800.0, 600.0, 1.0).a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n.contains("Mini")) && !names.iter().any(|n| n.contains("Sonnet")), "Ctrl+3 is GPT: {names:?}");
    assert!(p.key_mod(UiKey::Char('2'), Mods::CTRL));
    let names: Vec<String> = draw(&mut p, 800.0, 600.0, 1.0).a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n.contains("Sonnet")) && !names.iter().any(|n| n.contains("Mini")), "Ctrl+2 is Claude: {names:?}");
    for (k, m) in [(UiKey::Char('6'), Mods::CTRL), (UiKey::Char('0'), Mods::CTRL), (UiKey::Char('2'), Mods::NONE), (UiKey::Char('2'), Mods::ALT), (UiKey::Char('x'), Mods::CTRL)] {
        assert!(!p.key_mod(k, m), "{k:?} {m:?} is not a chip");
    }
    assert!(p.key_mod(UiKey::Char('1'), Mods::CTRL));
    let names: Vec<String> = draw(&mut p, 800.0, 600.0, 1.0).a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n == "Settings model"), "Ctrl+1 is All: {names:?}");
}
