//! F-SDK-9660 (lane ui-provider-dropdown, 2026-12-13): the choice of a `ModalForm` as a searchable dropdown (`dropdown`: type to filter, Up and Down and Enter, or a tap),
//! a choice of one or two options as a segmented switch, and a number field with minus and plus buttons.
//! Written first and seen to fail before the code existed (TDD-RULE.md).
//! To remove the feature: delete this file, its `mod` line in lib.rs, `dropdown`, `number_step`, `dropdown_matches`, the `Kind::Dropdown` arms and the code marked F-SDK-9660.

use crate::event::UiKey;
use crate::geom::Rect;
use crate::modalform::*;
use crate::widgetcheck_tests::*;

const KINDS: [&str; 6] = ["Ollama", "OpenAI", "Anthropic", "Lemonade", "Grok", "Auto-detect"];

fn typ(f: &mut ModalForm, s: &str) {
    for c in s.chars() {
        f.key(UiKey::Char(c));
    }
}

fn draw(f: &ModalForm, w: f32, h: f32, touch: bool, scale: f32) -> crate::list::DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| f.draw(c, th, m, r))
}

fn provider() -> ModalForm {
    ModalForm::new(800, "Add model provider").text("Name", "", "").dropdown("Type", &KINDS, 0, "type to search").text("Base URL", "", "")
}

#[test]
fn typing_filters_the_list_and_enter_takes_the_first_match_with_its_index_in_the_whole_list() {
    let mut f = provider();
    f.set_focus(1);
    assert_eq!(f.dropdown_matches(1).len(), 6, "an empty search shows every option");
    assert_eq!(f.key(UiKey::Char('a')), FormEvent::Changed(1));
    assert_eq!(f.dropdown_matches(1), ["Ollama", "OpenAI", "Anthropic", "Lemonade", "Auto-detect"], "the options with an a in them, in the list's order");
    typ(&mut f, "n");
    assert_eq!(f.dropdown_matches(1), ["Anthropic"], "an: only Anthropic");
    f.key(UiKey::Backspace);
    f.key(UiKey::Backspace);
    typ(&mut f, "GROK");
    assert_eq!(f.dropdown_matches(1), vec!["Grok".to_string()], "case does not matter");
    assert_eq!(f.key(UiKey::Enter), FormEvent::Changed(1), "Enter takes the match instead of walking on");
    assert_eq!(f.choice_of(1), 4, "the index in the whole list, not in the filtered one");
    assert_eq!(f.focus(), 1, "the keyboard stays on the field");
    assert_eq!(f.dropdown_matches(1).len(), 6, "the search is cleared after a pick");
    assert_eq!(f.key(UiKey::Enter), FormEvent::None, "closed again: Enter walks to the next field");
    assert_eq!(f.focus(), 2);
}

#[test]
fn up_and_down_move_the_highlight_inside_an_open_list_and_esc_closes_before_it_cancels() {
    let mut f = provider();
    f.set_focus(1);
    assert!(!f.dropdown_open(1));
    f.key(UiKey::Down);
    assert!(f.dropdown_open(1), "Down opens the list instead of leaving the field");
    assert_eq!(f.focus(), 1);
    f.key(UiKey::Down);
    f.key(UiKey::Down);
    assert_eq!(f.key(UiKey::Enter), FormEvent::Changed(1));
    assert_eq!(f.choice_of(1), 2, "two Downs from the first option");
    f.key(UiKey::Down);
    f.key(UiKey::Up);
    f.key(UiKey::Up);
    f.key(UiKey::Up);
    assert_eq!(f.key(UiKey::Enter), FormEvent::Changed(1));
    assert_eq!(f.choice_of(1), 5, "Up from the first option wraps to the last");
    typ(&mut f, "zz");
    assert!(f.dropdown_matches(1).is_empty());
    assert_eq!(f.key(UiKey::Enter), FormEvent::None, "nothing to take, nothing happens");
    assert_eq!(f.choice_of(1), 5);
    assert_eq!(f.key(UiKey::Esc), FormEvent::None, "Esc clears the search first");
    assert!(!f.dropdown_open(1));
    assert_eq!(f.key(UiKey::Esc), FormEvent::Cancel, "and cancels the form the second time");
    assert_eq!(f.key(UiKey::Tab), FormEvent::None);
    assert_eq!(f.focus(), 2, "Tab leaves the field");
}

#[test]
fn a_tap_opens_the_list_and_a_tap_on_an_option_takes_it_by_name() {
    let mut f = provider();
    let d = draw(&f, 900.0, 700.0, false, 1.0);
    assert!(d.texts().contains(&"Ollama"), "the chosen option is shown in the box: {:?}", d.texts());
    let (_, hit) = hit_named(&d, "Type");
    assert_eq!(hit.value, "Ollama");
    f.action(action_named(&d, "Type"));
    assert!(f.dropdown_open(1));
    let d = draw(&f, 900.0, 700.0, false, 1.0);
    for k in KINDS {
        hit_named(&d, &format!("Option {k}"));
    }
    assert_eq!(f.action(action_named(&d, "Option Lemonade")), FormEvent::Changed(1));
    assert_eq!(f.choice_of(1), 3);
    assert!(!f.dropdown_open(1), "a pick closes the list");
    let d = draw(&f, 900.0, 700.0, false, 1.0);
    assert!(d.a11y().iter().all(|n| !n.name.starts_with("Option ")), "a closed list has no option buttons");
    assert_eq!(hit_named(&d, "Type").1.value, "Lemonade");
    // a filtered list: the tap names the option, the index is the one in the whole list
    f.set_focus(1);
    typ(&mut f, "open");
    let d = draw(&f, 900.0, 700.0, false, 1.0);
    assert_eq!(f.action(action_named(&d, "Option OpenAI")), FormEvent::Changed(1));
    assert_eq!(f.choice_of(1), 1);
}

#[test]
fn a_long_list_shows_a_few_options_and_says_how_many_more_a_search_would_show() {
    let many: Vec<String> = (0..30).map(|i| format!("model-{i:02}")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut f = ModalForm::new(0, "t").dropdown("Model", &refs, 0, "");
    f.key(UiKey::Down);
    let d = draw(&f, 900.0, 900.0, false, 1.0);
    let shown = d.a11y().iter().filter(|n| n.name.starts_with("Option ")).count();
    assert!(shown > 0 && shown <= 6, "{shown}");
    assert!(d.texts().iter().any(|t| t.contains("more") && t.contains("keep typing")), "{:?}", d.texts());
    for _ in 0..10 {
        f.key(UiKey::Down);
    }
    let d = draw(&f, 900.0, 900.0, false, 1.0);
    assert!(d.a11y().iter().any(|n| n.name == "Option model-10"), "the list follows the highlight");
    assert_eq!(f.key(UiKey::Enter), FormEvent::Changed(0));
    assert_eq!(f.choice_of(0), 10);
}

#[test]
fn one_or_two_options_are_a_segmented_switch_with_one_button_each_and_three_are_not() {
    let mut f = ModalForm::new(0, "t").choice("Mode", &["Off", "On"], 0, "").choice("Kind", &["A", "B", "C"], 0, "");
    let d = draw(&f, 900.0, 700.0, false, 1.0);
    hit_named(&d, "Option Off");
    hit_named(&d, "Option On");
    assert!(d.a11y().iter().all(|n| n.name != "Option A"), "three options keep the arrows");
    hit_named(&d, "Next Kind");
    assert_eq!(f.action(action_named(&d, "Option On")), FormEvent::Changed(0));
    assert_eq!(f.choice_of(0), 1);
    assert_eq!(f.action(action_named(&d, "Option On")), FormEvent::None, "the option that is on already changes nothing");
    assert_eq!(f.action(action_named(&d, "Option Off")), FormEvent::Changed(0));
    assert_eq!(f.choice_of(0), 0);
    f.set_focus(0);
    assert_eq!(f.key(UiKey::Right), FormEvent::Changed(0), "Left and Right still switch");
    assert_eq!(f.choice_of(0), 1);
}

#[test]
fn a_number_has_minus_and_plus_buttons_that_step_stay_inside_min_and_max_and_start_from_an_empty_box() {
    let mut f = ModalForm::new(0, "t").number("Port", "8080", Some(1.0), Some(8082.0), "");
    let d = draw(&f, 900.0, 700.0, false, 1.0);
    hit_named(&d, "Decrease Port");
    assert_eq!(f.action(action_named(&d, "Increase Port")), FormEvent::Changed(0));
    assert_eq!(f.number_of(0), Some(8081.0));
    f.action(action_named(&d, "Increase Port"));
    f.action(action_named(&d, "Increase Port"));
    assert_eq!(f.number_of(0), Some(8082.0), "the maximum holds");
    assert_eq!(f.action(action_named(&d, "Increase Port")), FormEvent::None);
    f.set_value(0, "1");
    assert_eq!(f.action(action_named(&d, "Decrease Port")), FormEvent::None, "the minimum holds");
    assert_eq!(f.number_of(0), Some(1.0));
    f.set_value(0, "");
    f.action(action_named(&d, "Increase Port"));
    assert_eq!(f.number_of(0), Some(1.0), "an empty box starts from the minimum");
    f.set_value(0, "abc-");
    f.action(action_named(&d, "Increase Port"));
    assert_eq!(f.number_of(0), Some(1.0), "text that is not a number starts from the minimum too");
    // a step of ten, and a step with a decimal
    let mut g = ModalForm::new(0, "t").number("Size", "100", None, None, "").number_step(10.0).number("Temp", "0.5", Some(0.0), Some(2.0), "").number_step(0.1);
    let d = draw(&g, 900.0, 700.0, false, 1.0);
    g.action(action_named(&d, "Increase Size"));
    assert_eq!(g.value(0), "110");
    g.action(action_named(&d, "Decrease Size"));
    g.action(action_named(&d, "Decrease Size"));
    assert_eq!(g.value(0), "90", "no minimum: it goes on below");
    g.action(action_named(&d, "Increase Temp"));
    assert_eq!(g.value(1), "0.6", "no 0.6000000000000001");
    // the typed value is still the way to type a number
    g.set_focus(0);
    g.set_value(0, "7");
    assert!(g.validate());
}

fn everything() -> ModalForm {
    ModalForm::new(700, "Add a provider")
        .text("Name", "work", "lowercase letters and digits")
        .dropdown("Type", &KINDS, 1, "type to search the list")
        .choice("Plain http", &["No", "Yes"], 0, "")
        .number("Port", "8080", Some(1.0), Some(65535.0), "")
        .secret("API key", "stored in your vault")
}

#[test]
fn the_dropdown_open_the_switch_and_the_stepper_are_named_big_enough_and_inside_at_three_sizes_and_both_text_sizes() {
    for (w, h, touch) in [(1280.0, 720.0, false), (800.0, 480.0, false), (360.0, 640.0, true)] {
        for scale in SCALES {
            let area = Rect::new(0.0, 0.0, w, h);
            for focus in 0..5 {
                let mut f = everything();
                f.set_focus(focus);
                if focus == 1 {
                    f.key(UiKey::Down);
                    typ(&mut f, "a");
                }
                draw(&f, w, h, touch, scale);
                let dl = draw(&f, w, h, touch, scale);
                let n = check_hits(&visible_only(&dl, area), area, &metrics(w, h, touch, scale), "ModalForm pick");
                check_ink_inside(&dl, area, "ModalForm pick");
                assert!(n >= 3, "{w}x{h} text {scale}: got {n}");
                for (_, hit) in hits(&dl) {
                    assert!(f.owns(hit.action), "{}", hit.name);
                }
                if !f.scrolls() {
                    hit_named(&dl, "Type");
                    hit_named(&dl, "Option No");
                    hit_named(&dl, "Increase Port");
                    if focus == 1 {
                        hit_named(&dl, "Option Anthropic");
                    }
                }
            }
        }
    }
}

#[test]
fn the_action_block_did_not_grow_because_apps_place_forms_a_fixed_distance_apart() {
    assert_eq!(ACTIONS, 96, "the widgets bench puts two forms 100 apart; a bigger block makes their buttons collide");
    assert_eq!(MAX_SHOWN, 6);
    // an option of the list is a number inside the block of its form, and a form 100 away does not own it
    let f = provider().with_base(1000);
    let g = provider().with_base(1100);
    assert!(f.owns(1000 + ACTIONS - 1) && !g.owns(1000 + ACTIONS - 1));
}
