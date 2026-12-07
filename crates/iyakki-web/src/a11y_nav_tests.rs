use super::*;
use crate::a11y::from_html;

/// Document order: One (0), Go (1), Hidden stop (2), Second (3), First (4), Off (5), Pick a (6), Pick b (7), Pick c (8), Two (9).
const TABS: &str = r##"<a href="/one">One</a><button>Go</button>
<input type="text" tabindex="-1" aria-label="Hidden stop">
<input type="text" tabindex="2" aria-label="Second">
<input type="text" tabindex="1" aria-label="First">
<button disabled>Off</button>
<input type="radio" name="g" aria-label="Pick a">
<input type="radio" name="g" aria-label="Pick b" checked>
<input type="radio" name="g" aria-label="Pick c">
<a href="/two">Two</a>"##;

const DOC: &str = r##"<html><body>
<header><a href="#main">Skip to main content</a></header>
<nav aria-label="Primary"><ul><li><a href="/a">Alpha</a></li><li><a href="/b">Beta</a></li></ul></nav>
<main id="main"><h1>Title</h1><h2>Sub</h2><p>text</p><h3>Deep</h3><h2 id="later">Later</h2>
<form><label>Email <input type="text" name="e"></label><input type="checkbox" name="c"><button>Send</button></form>
<table><tr><td>1</td></tr></table>
<img src="x.png" alt="Logo">
</main></body></html>"##;

fn position_of(t: &A11yTree, name: &str) -> usize {
    t.nodes.iter().position(|n| n.name == name).unwrap_or_else(|| panic!("no node named {name:?}"))
}

fn names_in(t: &A11yTree, order: &[usize]) -> Vec<String> {
    order.iter().map(|&i| t.nodes[i].name.clone()).collect()
}

#[test]
fn quick_keys_map_letters_to_kinds_and_case_to_direction() {
    assert_eq!(quick_key('h'), Some((Quick::Heading, false)));
    assert_eq!(quick_key('H'), Some((Quick::Heading, true)));
    assert_eq!(quick_key('l'), Some((Quick::Link, false)));
    assert_eq!(quick_key('L'), Some((Quick::Link, true)));
    assert_eq!(quick_key('f'), Some((Quick::Field, false)));
    assert_eq!(quick_key('B'), Some((Quick::Button, true)));
    assert_eq!(quick_key('t'), Some((Quick::Table, false)));
    assert_eq!(quick_key('r'), Some((Quick::Landmark, false)));
    assert_eq!(quick_key('i'), Some((Quick::List, false)));
    assert_eq!(quick_key('G'), Some((Quick::Image, true)));
}

#[test]
fn digits_go_forward_to_a_level_and_shifted_digits_go_back() {
    assert_eq!(quick_key('1'), Some((Quick::HeadingLevel(1), false)));
    assert_eq!(quick_key('6'), Some((Quick::HeadingLevel(6), false)));
    assert_eq!(quick_key('!'), Some((Quick::HeadingLevel(1), true)));
    assert_eq!(quick_key('#'), Some((Quick::HeadingLevel(3), true)));
    assert_eq!(quick_key('^'), Some((Quick::HeadingLevel(6), true)));
}

#[test]
fn keys_that_mean_nothing_are_not_quick_keys() {
    for c in ['x', '7', '0', ' ', 'Z', '&'] {
        assert_eq!(quick_key(c), None, "{c:?}");
    }
}

#[test]
fn each_quick_kind_has_its_words_for_a_message() {
    assert_eq!(Quick::Heading.plural(), "headings");
    assert_eq!(Quick::HeadingLevel(2).plural(), "headings of that level");
    assert_eq!(Quick::Field.plural(), "form fields");
    assert_eq!(Quick::Landmark.plural(), "landmarks");
    assert_eq!(Quick::Image.plural(), "images");
}

#[test]
fn h_finds_the_headings_in_page_order() {
    let t = from_html(DOC);
    let first = quick(&t, None, Quick::Heading, false).unwrap();
    assert_eq!(t.nodes[first].name, "Title");
    let second = quick(&t, Some(first), Quick::Heading, false).unwrap();
    assert_eq!(t.nodes[second].name, "Sub");
    let third = quick(&t, Some(second), Quick::Heading, false).unwrap();
    assert_eq!(t.nodes[third].name, "Deep");
    let fourth = quick(&t, Some(third), Quick::Heading, false).unwrap();
    assert_eq!(t.nodes[fourth].name, "Later");
    assert_eq!(quick(&t, Some(fourth), Quick::Heading, false), None, "no heading after the last");
}

#[test]
fn shift_h_goes_back_from_the_given_node_and_from_the_end_without_one() {
    let t = from_html(DOC);
    let later = position_of(&t, "Later");
    let back = quick(&t, Some(later), Quick::Heading, true).unwrap();
    assert_eq!(t.nodes[back].name, "Deep");
    let last = quick(&t, None, Quick::Heading, true).unwrap();
    assert_eq!(t.nodes[last].name, "Later");
}

#[test]
fn a_level_key_only_stops_at_that_level() {
    let t = from_html(DOC);
    let h2 = quick(&t, None, Quick::HeadingLevel(2), false).unwrap();
    assert_eq!(t.nodes[h2].name, "Sub");
    let next = quick(&t, Some(h2), Quick::HeadingLevel(2), false).unwrap();
    assert_eq!(t.nodes[next].name, "Later");
    let h3 = quick(&t, None, Quick::HeadingLevel(3), false).unwrap();
    assert_eq!(t.nodes[h3].name, "Deep");
    assert_eq!(quick(&t, None, Quick::HeadingLevel(5), false), None);
}

#[test]
fn wrapping_starts_again_from_the_other_end_and_says_so() {
    let t = from_html(DOC);
    let later = position_of(&t, "Later");
    assert_eq!(quick_wrap(&t, Some(later), Quick::Heading, false), Some((position_of(&t, "Title"), true)));
    let title = position_of(&t, "Title");
    assert_eq!(quick_wrap(&t, Some(title), Quick::Heading, true), Some((later, true)));
    assert_eq!(quick_wrap(&t, Some(title), Quick::Heading, false), Some((position_of(&t, "Sub"), false)));
}

#[test]
fn a_kind_that_is_not_on_the_page_has_nothing_to_go_to() {
    let t = from_html("<p>just text</p>");
    assert_eq!(quick(&t, None, Quick::Heading, false), None);
    assert_eq!(quick_wrap(&t, None, Quick::Table, true), None);
}

#[test]
fn quick_keys_find_links_buttons_fields_tables_lists_images_and_landmarks() {
    let t = from_html(DOC);
    assert_eq!(t.nodes[quick(&t, None, Quick::Link, false).unwrap()].name, "Skip to main content");
    assert_eq!(t.nodes[quick(&t, None, Quick::Button, false).unwrap()].name, "Send");
    assert!(t.nodes[quick(&t, None, Quick::Field, false).unwrap()].name.starts_with("Email"));
    assert_eq!(t.nodes[quick(&t, None, Quick::Table, false).unwrap()].role, Role::Table);
    assert_eq!(t.nodes[quick(&t, None, Quick::List, false).unwrap()].role, Role::List);
    assert_eq!(t.nodes[quick(&t, None, Quick::Image, false).unwrap()].name, "Logo");
    // the header (banner) is the first landmark; the next one is the navigation
    let first = quick(&t, None, Quick::Landmark, false).unwrap();
    assert!(t.is_landmark(first));
    let second = quick(&t, Some(first), Quick::Landmark, false).unwrap();
    assert_eq!(t.speak(second), "Primary, navigation landmark");
}

#[test]
fn a_position_past_the_end_finds_nothing_going_forward_and_the_last_going_back() {
    let t = from_html(DOC);
    assert_eq!(quick(&t, Some(usize::MAX - 1), Quick::Heading, false), None);
    assert_eq!(t.nodes[quick(&t, Some(usize::MAX - 1), Quick::Heading, true).unwrap()].name, "Later");
}

#[test]
fn tab_visits_links_buttons_and_fields_with_the_positive_tab_indexes_first() {
    let t = from_html(TABS);
    let order = tab_order(&t);
    assert_eq!(names_in(&t, &order), ["First", "Second", "One", "Go", "Pick b", "Two"]);
}

#[test]
fn a_negative_tab_index_and_a_disabled_control_are_never_tab_stops() {
    let t = from_html(TABS);
    let names = names_in(&t, &tab_order(&t));
    assert!(!names.contains(&"Hidden stop".to_string()));
    assert!(!names.contains(&"Off".to_string()));
}

#[test]
fn of_a_radio_group_only_the_chosen_button_is_a_tab_stop() {
    let t = from_html(TABS);
    let names = names_in(&t, &tab_order(&t));
    assert!(names.contains(&"Pick b".to_string()));
    assert!(!names.contains(&"Pick a".to_string()));
    assert!(!names.contains(&"Pick c".to_string()));
}

#[test]
fn a_group_with_nothing_chosen_stops_at_its_first_button() {
    let t = from_html(r##"<input type="radio" name="n" aria-label="X1"><input type="radio" name="n" aria-label="X2">"##);
    assert_eq!(names_in(&t, &tab_order(&t)), ["X1"]);
}

#[test]
fn a_disabled_radio_is_not_chosen_for_its_group() {
    let t = from_html(r##"<input type="radio" name="d" disabled aria-label="Dis"><input type="radio" name="d" aria-label="Ok">"##);
    assert_eq!(names_in(&t, &tab_order(&t)), ["Ok"]);
}

#[test]
fn a_page_with_nothing_to_focus_has_an_empty_tab_order() {
    let t = from_html("<p>text only</p>");
    assert!(tab_order(&t).is_empty());
    assert_eq!(tab_step(&t, None, false), None);
}

#[test]
fn tab_goes_round_the_page_and_shift_tab_goes_back() {
    let t = from_html(TABS);
    assert_eq!(tab_step(&t, None, false).map(|i| t.nodes[i].name.clone()), Some("First".into()));
    assert_eq!(tab_step(&t, None, true).map(|i| t.nodes[i].name.clone()), Some("Two".into()));
    let two = position_of(&t, "Two");
    assert_eq!(tab_step(&t, Some(two), false).map(|i| t.nodes[i].name.clone()), Some("First".into()));
    assert_eq!(tab_step(&t, Some(two), true).map(|i| t.nodes[i].name.clone()), Some("Pick b".into()));
    let first = position_of(&t, "First");
    assert_eq!(tab_step(&t, Some(first), true).map(|i| t.nodes[i].name.clone()), Some("Two".into()));
}

#[test]
fn tab_from_a_node_that_is_not_a_stop_goes_to_the_next_stop_in_page_order() {
    let t = from_html(TABS);
    // "Pick a" is not a stop: forward goes to the next stop after it in page order ("Pick b")
    let pick_a = position_of(&t, "Pick a");
    assert_eq!(tab_step(&t, Some(pick_a), false).map(|i| t.nodes[i].name.clone()), Some("Pick b".into()));
    // backwards goes to the last stop before it in page order ("Go")
    assert_eq!(tab_step(&t, Some(pick_a), true).map(|i| t.nodes[i].name.clone()), Some("Go".into()));
}

#[test]
fn arrow_keys_move_inside_a_radio_group_and_wrap() {
    let t = from_html(TABS);
    let b = position_of(&t, "Pick b");
    assert_eq!(radio_step(&t, b, false).map(|i| t.nodes[i].name.clone()), Some("Pick c".into()));
    assert_eq!(radio_step(&t, b, true).map(|i| t.nodes[i].name.clone()), Some("Pick a".into()));
    let c = position_of(&t, "Pick c");
    assert_eq!(radio_step(&t, c, false).map(|i| t.nodes[i].name.clone()), Some("Pick a".into()), "wraps round");
}

#[test]
fn arrow_keys_do_nothing_on_a_lone_radio_or_on_anything_that_is_not_a_radio() {
    let t = from_html(r##"<input type="radio" name="solo" aria-label="Only"><input type="text" aria-label="Plain">"##);
    assert_eq!(radio_step(&t, position_of(&t, "Only"), false), None);
    assert_eq!(radio_step(&t, position_of(&t, "Plain"), false), None);
    assert_eq!(radio_step(&t, 999, false), None);
}

#[test]
fn the_first_invalid_field_is_where_focus_goes_after_errors() {
    let t = from_html(r##"<form><input type="text" aria-label="Name"><input type="text" aria-label="Mail" aria-invalid="true"><input type="text" aria-label="Age" aria-invalid="true"></form>"##);
    assert_eq!(first_invalid(&t).map(|i| t.nodes[i].name.clone()), Some("Mail".into()));
}

#[test]
fn no_invalid_field_means_no_focus_target() {
    let t = from_html(r##"<input type="text" aria-label="Name">"##);
    assert_eq!(first_invalid(&t), None);
}

#[test]
fn a_skip_link_to_a_place_on_the_page_is_found() {
    let t = from_html(r##"<a href="#main">Skip to main content</a><a href="/x">Home</a><main id="main"><h1>Hi</h1></main>"##);
    let skip = skip_link(&t).unwrap();
    assert_eq!(t.nodes[skip].name, "Skip to main content");
    assert_eq!(fragment_target(&t, "#main"), Some(position_of_landmark_main(&t)));
}

fn position_of_landmark_main(t: &A11yTree) -> usize {
    t.nodes.iter().position(|n| n.role == Role::Landmark(crate::a11y::Landmark::Main)).expect("a main landmark")
}

#[test]
fn a_skip_link_must_be_among_the_first_six_tab_stops() {
    let five = "<a href=\"/n1\">N1</a><a href=\"/n2\">N2</a><a href=\"/n3\">N3</a><a href=\"/n4\">N4</a><a href=\"/n5\">N5</a>";
    let t = from_html(&format!("{five}<a href=\"#main\">Skip to main content</a><main id=\"main\"></main>"));
    assert_eq!(t.nodes[skip_link(&t).unwrap()].name, "Skip to main content");
    let t = from_html(&format!("{five}<a href=\"/n6\">N6</a><a href=\"#main\">Skip to main content</a><main id=\"main\"></main>"));
    assert_eq!(skip_link(&t), None, "the seventh stop is too late");
}

#[test]
fn a_skip_link_needs_a_fragment_that_exists_and_a_skip_like_name() {
    let no_target = from_html(r##"<a href="#nowhere">Skip to content</a><p>x</p>"##);
    assert_eq!(skip_link(&no_target), None);
    let not_a_fragment = from_html(r##"<a href="/skip">Skip navigation</a><main id="main"></main>"##);
    assert_eq!(skip_link(&not_a_fragment), None);
    let not_skip = from_html(r##"<a href="#main">Contact</a><main id="main"></main>"##);
    assert_eq!(skip_link(&not_skip), None);
}

#[test]
fn a_fragment_address_finds_the_element_with_that_id() {
    let t = from_html(r##"<h2 id="later">Later</h2><p>x</p>"##);
    assert_eq!(fragment_target(&t, "#later").map(|i| t.nodes[i].name.clone()), Some("Later".into()));
    assert_eq!(fragment_target(&t, "#nope"), None);
    assert_eq!(fragment_target(&t, "later"), None, "without the hash it is not a fragment");
}

#[test]
fn the_main_landmark_is_found_or_is_absent() {
    let t = from_html(DOC);
    assert_eq!(main_landmark(&t), Some(position_of_landmark_main(&t)));
    let none = from_html("<div><p>no landmarks</p></div>");
    assert_eq!(main_landmark(&none), None);
}

#[test]
fn the_rotor_titles_are_the_words_a_reader_hears() {
    assert_eq!(Rotor::Links.title(), "Links");
    assert_eq!(Rotor::Headings.title(), "Headings");
    assert_eq!(Rotor::Landmarks.title(), "Landmarks");
    assert_eq!(Rotor::Fields.title(), "Form fields");
}

#[test]
fn the_links_rotor_lists_every_link_and_uses_its_address_when_it_has_no_text() {
    let t = from_html(r##"<a href="/a">Alpha</a><a href="/b"></a>"##);
    let e = entries(&t, Rotor::Links);
    assert_eq!(e.iter().map(|x| x.label.as_str()).collect::<Vec<_>>(), ["Alpha", "/b"]);
    assert!(e.iter().all(|x| x.indent == 0));
    assert_eq!(t.nodes[e[1].node].href, "/b");
}

#[test]
fn the_headings_rotor_indents_by_level_minus_one() {
    let t = from_html("<h1>Top</h1><h3>Deep</h3>");
    let e = entries(&t, Rotor::Headings);
    assert_eq!(e, vec![Entry { node: e[0].node, label: "Top".into(), indent: 0 }, Entry { node: e[1].node, label: "Deep".into(), indent: 2 }]);
}

#[test]
fn the_landmarks_rotor_names_each_landmark_as_it_is_spoken() {
    let t = from_html(DOC);
    let labels: Vec<String> = entries(&t, Rotor::Landmarks).into_iter().map(|e| e.label).collect();
    assert!(labels.contains(&"Primary, navigation landmark".to_string()), "{labels:?}");
    assert!(labels.len() >= 2);
}

#[test]
fn the_form_fields_rotor_lists_the_fields_and_not_the_buttons() {
    let t = from_html(DOC);
    let labels: Vec<String> = entries(&t, Rotor::Fields).into_iter().map(|e| e.label).collect();
    assert!(labels.iter().any(|l| l.starts_with("Email")), "{labels:?}");
    assert!(!labels.iter().any(|l| l.contains("Send")), "a button is not a form field");
}

#[test]
fn filtering_puts_the_ones_that_start_with_the_text_first() {
    let all: Vec<Entry> = ["Pie x", "Apple pie", "Pie crust", "Banana"].iter().enumerate().map(|(i, l)| Entry { node: i, label: l.to_string(), indent: 0 }).collect();
    assert_eq!(filter(&all, "pie"), vec![0, 2, 1]);
    assert_eq!(filter(&all, "  PIE "), vec![0, 2, 1], "case and spaces around the text do not count");
    assert_eq!(filter(&all, "zzz"), Vec::<usize>::new());
}

#[test]
fn an_empty_filter_keeps_every_entry_in_order() {
    let all: Vec<Entry> = ["a", "b", "c"].iter().enumerate().map(|(i, l)| Entry { node: i, label: l.to_string(), indent: 0 }).collect();
    assert_eq!(filter(&all, "   "), vec![0, 1, 2]);
    assert_eq!(filter(&[], "x"), Vec::<usize>::new());
}
