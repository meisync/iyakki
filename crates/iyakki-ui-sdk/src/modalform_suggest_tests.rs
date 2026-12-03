//! F-SDK-3030 (added 2026-12-02, lane A2): suggestions under a field of `ModalForm` (the engine's completion of a query), drawn as buttons named for what they put in.
//! To remove the feature: delete this file, its `mod` line in lib.rs, `set_suggestions`, the `suggest` field and the chips drawn in `draw_fields` (marked F-SDK-3030).
//! Written first and seen to fail before the code existed (TDD-RULE.md).

use crate::modalform::*;
use crate::widgetcheck_tests::*;

fn form() -> ModalForm {
    ModalForm::new(800, "Panel").multiline("Query", "sum(rate(cpu_", 4, "in the language of the data source")
}

#[test]
fn a_suggestion_is_a_named_button_and_a_tap_puts_it_in_place_of_the_word_being_typed() {
    let mut f = form();
    f.set_suggestions(0, vec!["cpu_user".into(), "cpu_system".into()]);
    let d = record(900.0, 700.0, false, 1.0, &mut |c, th, m, r| f.draw(c, th, m, r));
    let (r, _) = hit_named(&d, "Suggestion cpu_user");
    assert!(r.w > 0.0 && r.h > 0.0);
    assert!(d.texts().iter().any(|t| *t == "cpu_system"), "{:?}", d.texts());
    let a = action_named(&d, "Suggestion cpu_system");
    assert_eq!(f.action(a), FormEvent::Changed(0));
    assert_eq!(f.raw(0), "sum(rate(cpu_system", "the word being typed (cpu_) is replaced, what came before stays");
    assert!(f.suggestions(0).is_empty(), "a taken suggestion is used up; the app offers new ones for the new text");
}

#[test]
fn a_word_is_letters_digits_and_the_signs_a_name_has_and_a_new_text_with_no_word_takes_the_suggestion_whole() {
    let mut f = ModalForm::new(800, "x").multiline("Query", "select * from ", 2, "");
    f.set_suggestions(0, vec!["metrics.cpu".into()]);
    let d = record(900.0, 700.0, false, 1.0, &mut |c, th, m, r| f.draw(c, th, m, r));
    f.action(action_named(&d, "Suggestion metrics.cpu"));
    assert_eq!(f.raw(0), "select * from metrics.cpu");
    let mut g = ModalForm::new(800, "x").multiline("Query", "up{job=\"a.b", 2, "");
    g.set_suggestions(0, vec!["a.bc".into()]);
    let d = record(900.0, 700.0, false, 1.0, &mut |c, th, m, r| g.draw(c, th, m, r));
    g.action(action_named(&d, "Suggestion a.bc"));
    assert_eq!(g.raw(0), "up{job=\"a.bc", "the dot belongs to the word");
}

#[test]
fn at_most_six_suggestions_are_kept_each_is_cut_and_a_field_that_is_not_text_keeps_none() {
    let mut f = ModalForm::new(800, "x").multiline("Query", "a", 2, "").choice("Kind", &["one", "two"], 0, "");
    f.set_suggestions(0, (0..20).map(|i| format!("name{i}")).collect());
    assert_eq!(f.suggestions(0).len(), 6);
    f.set_suggestions(0, vec!["y".repeat(500)]);
    assert!(f.suggestions(0)[0].chars().count() <= 80);
    f.set_suggestions(1, vec!["x".into()]);
    assert!(f.suggestions(1).is_empty());
    f.set_suggestions(9, vec!["x".into()]); // no such field: nothing happens
}

#[test]
fn suggestions_fit_at_the_five_sizes_and_triple_text_and_each_is_named_inside_the_pane() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let mut f = form();
            f.set_suggestions(0, vec!["cpu_user".into(), "cpu_system".into(), "cpu_idle".into(), "cpu_iowait".into(), "cpu_steal".into(), "cpu_nice".into()]);
            let d = record(w, h, touch, scale, &mut |c, th, m, r| f.draw(c, th, m, r));
            let (r, _) = hit_named(&d, "Suggestion cpu_user");
            assert!(r.w > 0.0 && r.h > 0.0, "{w}x{h} {scale}");
            check_ink_inside(&d, crate::geom::Rect::new(0.0, 0.0, w, h), "suggestions");
        }
    }
}
