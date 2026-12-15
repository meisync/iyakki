//! F-SDK-600, second slice (2026-12-02, lane C): option groups in a `Picker`. A group is a heading item (`Item::with_heading`) before its options; a
//! heading labels the options after it and is never a choice. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in
//! lib.rs; in picker.rs drop `is_heading`, the heading checks in `set_value`, `pick` and `open`.

use crate::event::UiKey;
use crate::listview::Item;
use crate::picker::*;

fn grouped() -> Picker {
    let mut p = Picker::new(700, "Model");
    p.set_options(vec![
        Item::new("g-local", "On this computer").with_heading(),
        Item::new("a", "Alpha"),
        Item::new("b", "Beta"),
        Item::new("g-cloud", "In the cloud").with_heading(),
        Item::new("c", "Gamma"),
    ]);
    p
}

#[test]
fn a_heading_is_not_a_value_and_set_value_refuses_it() {
    let mut p = grouped();
    assert!(!p.set_value("g-local"));
    assert_eq!(p.value(), None);
    assert!(p.set_value("c"));
    assert_eq!(p.value_label(), "Gamma");
}

#[test]
fn the_cursor_starts_on_the_first_option_not_on_the_first_heading() {
    let mut p = grouped();
    p.open();
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("a".into()), "Enter on the opening cursor takes the first option");
}

#[test]
fn down_steps_over_a_heading_and_up_steps_back_over_it() {
    let mut p = grouped();
    p.open();
    p.key(UiKey::Down); // b
    p.key(UiKey::Down); // over the heading to c
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("c".into()));
    p.open(); // the cursor opens on the chosen one
    p.key(UiKey::Up); // over the heading to b
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("b".into()));
}

#[test]
fn home_and_end_land_on_options() {
    let mut p = grouped();
    p.open();
    p.key(UiKey::End);
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("c".into()));
    p.open();
    p.key(UiKey::Home);
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("a".into()));
}

#[test]
fn a_tap_on_a_heading_chooses_nothing_and_the_panel_stays_open() {
    let mut p = grouped();
    p.open();
    let heading_action = {
        // draw the open panel and find the heading's row by its name
        let d = crate::widgetcheck_tests::record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| {
            p.draw(c, th, m, crate::geom::Rect::new(8.0, 8.0, 300.0, 40.0), r);
        });
        crate::widgetcheck_tests::hits(&d).into_iter().find(|(_, h)| h.name.contains("In the cloud")).map(|(_, h)| h.action).expect("the heading is drawn as a row")
    };
    assert_eq!(p.action(heading_action), PickerEvent::None);
    assert!(p.is_open(), "still open");
    assert_eq!(p.value(), None);
}

#[test]
fn a_filter_keeps_only_options_and_a_picker_of_only_headings_chooses_nothing() {
    let mut p = grouped();
    p.search_from = 2; // a search field for five options, so the filter can be typed
    p.set_options(p.options().to_vec());
    p.open();
    p.text("gam");
    assert_eq!(p.shown(), vec!["Gamma"]);
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("c".into()));
    let mut q = Picker::new(700, "Model");
    q.set_options(vec![Item::new("h", "Only a heading").with_heading()]);
    q.open();
    assert_eq!(q.key(UiKey::Enter), PickerEvent::None);
    assert_eq!(q.value(), None);
}
