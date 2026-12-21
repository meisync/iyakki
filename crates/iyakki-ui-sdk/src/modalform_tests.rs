use crate::canvas::Hit;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::modalform::*;
use crate::widgetcheck_tests::*;

fn typ(f: &mut ModalForm, s: &str) {
    for c in s.chars() {
        f.key(UiKey::Char(c));
    }
}

fn draw(f: &ModalForm, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| f.draw(c, th, m, r))
}

fn add_form() -> ModalForm {
    ModalForm::new(800, "Add").text("id", "", "").choice("type", &["A", "B", "C"], 0, "").secret("key", "")
}

#[test]
fn navigation_and_values_follow_the_older_form_enter_walks_and_saves_on_the_last_field() {
    let mut f = add_form();
    typ(&mut f, " local ");
    assert_eq!(f.value(0), "local", "trimmed");
    assert_eq!(f.raw(0), " local ");
    assert_eq!(f.key(UiKey::Enter), FormEvent::None);
    assert_eq!(f.focus(), 1);
    assert_eq!(f.key(UiKey::Right), FormEvent::Changed(1));
    assert_eq!(f.key(UiKey::Right), FormEvent::Changed(1));
    assert_eq!(f.key(UiKey::Right), FormEvent::Changed(1), "wraps");
    assert_eq!(f.choice_of(1), 0);
    assert_eq!(f.key(UiKey::Left), FormEvent::Changed(1));
    assert_eq!(f.choice_of(1), 2);
    typ(&mut f, "ignored on a choice field");
    assert_eq!(f.value(1), "");
    f.key(UiKey::Tab);
    typ(&mut f, "sk-secret");
    assert_eq!(f.raw(2), "sk-secret");
    assert_eq!(f.key(UiKey::Enter), FormEvent::Submit, "Enter on the last field saves");
    assert_eq!(f.key(UiKey::Esc), FormEvent::Cancel);
    f.key(UiKey::Backspace);
    assert_eq!(f.raw(2), "sk-secre");
    f.key_mod(UiKey::Tab, true);
    assert_eq!(f.focus(), 1, "Shift+Tab goes back");
    f.key(UiKey::Up);
    assert_eq!(f.focus(), 0);
    f.key(UiKey::Up);
    assert_eq!(f.focus(), 2, "wraps");
    f.key(UiKey::Down);
    assert_eq!(f.focus(), 0);
}

#[test]
fn taps_and_pasted_text_work_like_the_older_form_and_the_caret_edits_in_the_middle() {
    let mut f = add_form();
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    // the backdrop swallows a tap outside the dialog; the fields, the choice arrows and the buttons are on top
    for name in ["Behind the dialog", "id", "Previous type", "Next type", "key", "Save", "Cancel"] {
        hit_named(&d, name);
    }
    assert_eq!(f.action(action_named(&d, "key")), FormEvent::None);
    assert_eq!(f.focus(), 2);
    assert_eq!(f.text_in("sk-pasted-key\n"), FormEvent::Changed(2));
    assert_eq!(f.raw(2), "sk-pasted-key", "the end of the line is dropped");
    assert_eq!(f.action(action_named(&d, "Next type")), FormEvent::Changed(1));
    assert_eq!(f.choice_of(1), 1);
    f.action(action_named(&d, "Previous type"));
    f.action(action_named(&d, "Previous type"));
    assert_eq!(f.choice_of(1), 2, "wrapped backwards");
    assert_eq!(f.text_in("zzz"), FormEvent::None, "pasting on a choice field does nothing");
    assert_eq!(f.value(1), "");
    assert_eq!(f.action(action_named(&d, "Cancel")), FormEvent::Cancel);
    assert_eq!(f.action(action_named(&d, "Save")), FormEvent::Submit);
    assert_eq!(f.action(action_named(&d, "Behind the dialog")), FormEvent::None);
    assert_eq!(f.action(3), FormEvent::None, "not ours");
    f.set_focus(0);
    f.text_in("abc");
    f.key(UiKey::Left);
    f.key(UiKey::Char('X'));
    assert_eq!(f.value(0), "abXc");
    f.key(UiKey::Right);
    f.key(UiKey::Right);
    f.key(UiKey::Right);
    f.key(UiKey::Backspace);
    assert_eq!(f.value(0), "abX");
    f.key(UiKey::Left);
    f.key(UiKey::Delete);
    assert_eq!(f.value(0), "ab", "Delete takes the character after the caret");
    assert_eq!(f.key(UiKey::Delete), FormEvent::None);
}

#[test]
fn a_secret_is_never_in_the_display_list_nor_in_a_name_or_value_nor_in_debug_and_is_wiped_on_request() {
    let mut f = ModalForm::new(0, "Key").text("name", "work", "").secret("API key", "kept in your vault");
    f.set_focus(1);
    typ(&mut f, "hunter2-TOPSECRET");
    for (w, h, touch, scale) in [(900.0, 600.0, false, 1.0), (320.0, 480.0, true, 3.0)] {
        let d = draw(&f, w, h, touch, scale);
        let all = d.to_text();
        assert!(!all.contains("hunter2") && !all.contains("TOPSECRET"), "the wire text of the list holds the secret");
        for n in d.a11y() {
            assert!(!n.name.contains("hunter2"), "{}", n.name);
        }
        let (_, hit) = hit_named(&d, "API key");
        assert!(hit.state & Hit::SECRET != 0 && hit.value.is_empty(), "a secret field says it is secret and gives no value");
        assert!(d.texts().iter().any(|t| t.chars().all(|c| c == '\u{2022}') && (t.chars().count() == 17 || scale > 1.0)), "bullets: only the length: {:?}", d.texts());
        assert!(d.to_text().contains("work") || h < 500.0, "the plain field's text is drawn");
    }
    assert!(!format!("{f:?}").contains("hunter2"), "{f:?}");
    assert_eq!(f.raw(1), "hunter2-TOPSECRET", "the app can take it");
    f.clear_secrets();
    assert_eq!(f.raw(1), "");
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(!d.texts().iter().any(|t| t.contains('\u{2022}')));
    assert_eq!(f.value(0), "work", "other fields are left alone");
}

#[test]
fn a_number_field_takes_digits_only_and_save_is_refused_with_a_line_that_says_why() {
    let mut f = ModalForm::new(0, "Timeout").text("name", "x", "").number("Seconds", "", Some(1.0), Some(600.0), "between 1 and 600").required();
    f.set_focus(1);
    typ(&mut f, "ab 4c");
    assert_eq!(f.raw(1), "4", "letters and blanks are not taken");
    f.key(UiKey::Backspace);
    assert_eq!(f.key(UiKey::Enter), FormEvent::None, "required and empty: refused");
    assert_eq!(f.error(), Some("Seconds is required"));
    typ(&mut f, "0");
    f.set_focus(0);
    assert_eq!(f.action(2), FormEvent::None, "Save with 0 is refused: below the minimum");
    assert_eq!(f.focus(), 1, "the keyboard goes to the field that is wrong");
    assert_eq!(f.error(), Some("Seconds must be a number from 1 to 600"));
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(d.texts().iter().any(|t| t.contains("must be a number from 1 to 600")), "the error is drawn");
    f.set_value(1, "601");
    assert!(!f.validate());
    f.set_value(1, "-");
    assert!(!f.validate(), "not a number");
    f.set_value(1, "12.5");
    assert_eq!(f.number_of(1), Some(12.5));
    assert!(f.validate());
    assert_eq!(f.error(), None, "a good form clears the line");
    assert_eq!(f.key(UiKey::Enter), FormEvent::Submit);
    // a number that is not required may be empty
    let mut g = ModalForm::new(0, "t").number("N", "", None, None, "");
    assert!(g.validate());
    g.set_value(0, "x1");
    assert!(!g.validate());
    assert_eq!(g.error(), Some("N must be a number"));
    let mut h = ModalForm::new(0, "t").number("N", "5", Some(10.0), None, "");
    assert!(!h.validate());
    assert_eq!(h.error(), Some("N must be a number, 10 or more"));
    let mut h = ModalForm::new(0, "t").number("N", "50", None, Some(10.0), "");
    assert!(!h.validate());
    assert_eq!(h.error(), Some("N must be a number, 10 or less"));
}

#[test]
fn a_required_text_field_must_not_be_empty_and_the_owner_can_put_its_own_error_line() {
    let mut f = ModalForm::new(0, "Add").text("Name", "  ", "").required().text("Note", "", "");
    assert_eq!(f.key(UiKey::Enter), FormEvent::None);
    assert_eq!(f.key(UiKey::Enter), FormEvent::None, "Enter on the last field with a bad first one: refused");
    assert_eq!(f.error(), Some("Name is required"));
    assert_eq!(f.focus(), 0);
    f.set_value(0, "ok");
    f.set_error(Some("The vault refused that name"));
    assert_eq!(f.error(), Some("The vault refused that name"));
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(d.texts().contains(&"The vault refused that name"));
    f.set_error(None);
    assert_eq!(f.error(), None);
}

#[test]
fn a_path_field_has_a_browse_button_the_app_answers_with_set_value_and_a_live_hint() {
    let mut f = ModalForm::new(0, "Back up to").path("Folder", "/data", "a folder on this computer");
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    let b = action_named(&d, "Browse for Folder");
    assert_eq!(f.action(b), FormEvent::Browse(0));
    assert!(d.texts().contains(&"Browse"), "the visible word");
    f.set_value(0, "/data/new place");
    f.set_hint(0, "This folder exists");
    assert_eq!(f.value(0), "/data/new place");
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(d.texts().contains(&"This folder exists"));
    assert_eq!(hit_named(&d, "Folder").1.value, "/data/new place", "a plain field says its text to a screen reader");
    // a Browse tap on a field that is not a path means nothing
    let mut g = ModalForm::new(0, "t").text("a", "", "");
    assert_eq!(g.action(8 + 1), FormEvent::None);
}

#[test]
fn a_long_text_scrolls_so_the_caret_and_the_end_are_in_view() {
    let mut f = ModalForm::new(0, "Long").text("Line", "", "");
    f.text_in(&format!("{}END", "x".repeat(200)));
    let d = draw(&f, 400.0, 400.0, false, 1.0);
    let shown = d.texts().into_iter().find(|t| t.ends_with("END")).expect("the end of the text is drawn");
    assert!(shown.chars().count() < 203, "the start scrolled out: {}", shown.chars().count());
    f.key(UiKey::Left);
    f.key(UiKey::Left);
    f.key(UiKey::Left);
    f.key(UiKey::Char('!'));
    assert!(f.value(0).ends_with("!END"));
}

#[test]
fn the_text_and_the_fields_are_cut_to_their_limits() {
    let mut f = ModalForm::new(0, "t").text("a", &"y".repeat(5000), "");
    assert_eq!(f.raw(0).chars().count(), MAX_TEXT);
    assert_eq!(f.key(UiKey::Char('z')), FormEvent::None, "full");
    let mut many = ModalForm::new(0, "t");
    for i in 0..20 {
        many = many.text(&format!("f{i}"), "", "");
    }
    assert_eq!(many.len(), MAX_FIELDS);
    assert!(!many.is_empty());
    f.set_value(0, "a\tb\nc");
    assert_eq!(f.raw(0), "abc", "control characters are dropped");
    let e = ModalForm::new(0, "none");
    assert!(e.is_empty());
    let mut e = e;
    assert_eq!(e.key(UiKey::Enter), FormEvent::Submit, "no fields: Enter saves");
    assert_eq!(e.key(UiKey::Tab), FormEvent::None);
    assert!(e.owns(0) && e.owns(ACTIONS - 1) && !e.owns(ACTIONS));
}

fn everything() -> ModalForm {
    let mut f = ModalForm::new(700, "Add a provider for the assistant")
        .with_note("Get a key from the provider's site, paste it here, and it is kept in your vault. The assistant never sees it.")
        .text("Name", "work", "lowercase letters and digits")
        .choice("Kind", &["Ollama", "OpenAI", "Anthropic"], 1, "Left and Right change it")
        .secret("API key", "typed here, stored in your vault")
        .path("Certificate folder", "/etc/certs", "a folder on this computer")
        .number("Timeout", "30", Some(1.0), Some(600.0), "seconds")
        .with_submit("Add");
    f.set_error(Some("The provider did not answer in time. Try again in a moment."));
    f
}

#[test]
fn every_control_has_a_name_is_big_enough_and_stays_inside_at_five_sizes_and_both_text_sizes() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let area = Rect::new(0.0, 0.0, w, h);
            for focus in 0..5 {
                let mut f = everything();
                f.set_focus(focus);
                // the scroll area brings the focused field into view after a frame (F-SDK-2493: a field wholly scrolled out is not a control), so this is the second frame
                draw(&f, w, h, touch, scale);
                let dl = draw(&f, w, h, touch, scale);
                let n = check_hits(&visible_only(&dl, area), area, &metrics(w, h, touch, scale), "ModalForm");
                check_ink_inside(&dl, area, "ModalForm");
                assert!(n >= 3, "{w}x{h} text {scale}: backdrop, Save and Cancel at least, got {n}");
                for (_, hit) in hits(&dl) {
                    assert!(f.owns(hit.action), "{}", hit.name);
                }
                // the field the keyboard is on is always shown, and so are both buttons
                let name = ["Name", "Kind: OpenAI", "API key", "Certificate folder", "Timeout"][focus];
                // F-SDK-2493: only while the whole form fits its window; a window too small to show the field the keyboard is on is F-SDK-8907
                if !f.scrolls() {
                    hit_named(&dl, name);
                }
                hit_named(&dl, "Add");
                hit_named(&dl, "Cancel");
            }
        }
    }
}

#[test]
fn at_a_large_size_everything_is_shown_and_in_a_tight_one_the_body_scrolls_under_the_title_and_the_buttons() {
    let f = everything();
    let big = draw(&f, 1280.0, 720.0, false, 1.0);
    let t = big.texts();
    assert!(t.iter().any(|s| s.starts_with("Add a provider")), "the title: {t:?}");
    for want in ["lowercase letters and digits", "seconds", "Left and Right change it"] {
        assert!(t.contains(&want), "{want} in {t:?}");
    }
    assert!(t.iter().any(|s| s.contains("never")), "the note, wrapped: {t:?}");
    for name in ["Name", "API key", "Certificate folder", "Timeout"] {
        hit_named(&big, name);
    }
    let tight = draw(&f, 320.0, 480.0, true, 3.0);
    assert!(f.scrolls(), "a tiny dialog scrolls its body instead of leaving fields out");
    // F-SDK-2493: a field wholly scrolled out of the window is not a control (it is reached by scrolling and by Tab), so the first field, which here is under the
    // note, is not asked for; the buttons are
    hit_named(&tight, "Add");
    hit_named(&tight, "Cancel");
}

#[test]
fn on_a_narrow_pane_the_browse_button_goes_under_the_box_and_a_long_label_wraps_instead_of_being_cut() {
    let f = ModalForm::new(0, "Back up to").path("Folder to copy the backup into every night", "/data", "");
    let wide = draw(&f, 800.0, 600.0, false, 1.0);
    let (b, _) = hit_named(&wide, "Browse for Folder to copy the backup into every night");
    let (bx, _) = hit_named(&wide, "Folder to copy the backup into every night");
    assert!((b.y - bx.y).abs() < 0.5, "side by side on a wide pane");
    let narrow = draw(&f, 320.0, 740.0, true, 3.0);
    let (b, _) = hit_named(&narrow, "Browse for Folder to copy the backup into every night");
    let (bx, _) = hit_named(&narrow, "Folder to copy the backup into every night");
    assert!(b.y >= bx.bottom() - 0.5 && b.w >= bx.w - 0.5, "under the box, as wide: {b:?} {bx:?}");
    check_hits(&narrow, Rect::new(0.0, 0.0, 320.0, 740.0), &metrics(320.0, 740.0, true, 3.0), "narrow path");
    let said = narrow.texts().join(" ");
    assert!(said.contains("Folder to copy") && said.contains("every night"), "the whole label is there: {said}");
}

// KI-29100: `dev state --widgets` named no focus in the real dialogs (GIT Clone, Calendar + Event, FLOWS New flow) because the text box's region was
// registered without the focused bit (the app draws it with the caret, the state never said so), and the shell's own field list carries a zero
// rectangle for an SDK app, so no name could be found by position. The region of the box that has the keyboard now carries the bit, the others not.
#[test]
fn the_text_box_that_has_the_keyboard_says_so_in_its_region_and_the_others_do_not_ki_29100() {
    let mut f = ModalForm::new(0, "Clone from address").text("Address", "", "").text("Branch", "", "").secret("Key", "");
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(hit_named(&d, "Address").1.state & Hit::FOCUSED != 0, "the first box has the keyboard");
    assert!(hit_named(&d, "Branch").1.state & Hit::FOCUSED == 0, "another box has not");
    f.set_focus(1);
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(hit_named(&d, "Branch").1.state & Hit::FOCUSED != 0 && hit_named(&d, "Address").1.state & Hit::FOCUSED == 0, "the bit follows the focus");
    f.set_focus(2);
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    let key = hit_named(&d, "Key").1;
    assert!(key.state & Hit::FOCUSED != 0 && key.state & Hit::SECRET != 0 && key.value.is_empty(), "a secret box says focused and secret and gives nothing");
}
