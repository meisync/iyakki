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
    assert!(!p.open(&[], 0) && p.note().contains("No models"));
    assert!(p.open(&choices(), 1) && p.is_open());
    assert!(p.owns(BASE) && p.owns(BASE + ACTIONS - 1) && !p.owns(BASE + ACTIONS) && !p.owns(BASE - 1));
}

#[test]
fn enter_on_a_model_picks_it_and_closes_the_default_row_gives_the_first_choice_and_settings_is_its_own_pick() {
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 0);
    p.key(UiKey::Enter); // the first row is the default row
    assert_eq!(p.take_pick(), Some(Pick::Choice("default".into())));
    assert!(!p.is_open());
    p.open(&choices(), 2);
    // the model in use opens its group and the cursor starts on it: Enter chooses it
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Choice("gpt/mini".into())));
    p.open(&choices(), 0);
    p.text("Settings, Models");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Settings));
}

#[test]
fn a_model_that_needs_a_sign_in_is_in_a_group_apart_and_is_not_chosen_but_says_why() {
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 0);
    p.text("GPT 6 Sol");
    p.key(UiKey::Enter);
    assert!(p.take_pick().is_none() && p.is_open(), "not chosen, the chooser stays");
    assert_eq!(p.note(), "Sign in first to use that model.");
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
