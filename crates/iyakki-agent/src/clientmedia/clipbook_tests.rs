use super::clipbook::*;

fn texts(b: &ClipBook, who: &str) -> Vec<String> {
    b.list(who).into_iter().map(|i| i.text).collect()
}

#[test]
fn the_book_keeps_the_five_newest_text_items_newest_first_with_numbers_that_never_repeat() {
    let b = ClipBook::new();
    let mut ids = Vec::new();
    for n in 0..7 {
        ids.push(b.offer("ann", "dev1", &format!("item {n}"), 1000 * n).unwrap());
    }
    assert_eq!(texts(&b, "ann"), ["item 6", "item 5", "item 4", "item 3", "item 2"]);
    assert_eq!(KEEP, 5);
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 7, "a number is never used twice, so an old number cannot name a newer item");
    assert!(b.get("ann", ids[0]).is_none(), "the oldest fell out");
    assert_eq!(b.get("ann", ids[6]).as_deref(), Some("item 6"));
}

#[test]
fn copies_on_the_computer_and_offers_from_a_phone_are_both_listed_with_where_they_came_from() {
    let b = ClipBook::new();
    assert!(b.computer_copied("ann", "from the desk", 0).is_some());
    b.offer("ann", "dev1", "from the phone", 1000).unwrap();
    let l = b.list("ann");
    assert_eq!((l[0].text.as_str(), l[0].from), ("from the phone", Origin::Phone));
    assert_eq!((l[1].text.as_str(), l[1].from), ("from the desk", Origin::Computer));
    assert_eq!(Origin::Phone.word(), "phone");
    assert_eq!(Origin::Computer.word(), "computer");
}

#[test]
fn another_person_has_their_own_list() {
    let b = ClipBook::new();
    b.offer("ann", "d", "ann's", 0).unwrap();
    b.offer("bob", "d", "bob's", 0).unwrap();
    assert_eq!(texts(&b, "ann"), ["ann's"]);
    assert_eq!(texts(&b, "bob"), ["bob's"]);
    let id = b.list("ann")[0].id;
    assert!(b.get("bob", id).is_none() || b.get("bob", id).as_deref() == Some("bob's"), "a number of ann's list never opens ann's text for bob");
    assert_ne!(b.get("bob", id).as_deref(), Some("ann's"));
}

#[test]
fn the_same_text_is_listed_once_and_moves_to_the_front() {
    let b = ClipBook::new();
    let first = b.offer("ann", "d", "same", 0).unwrap();
    b.offer("ann", "d", "other", 1000).unwrap();
    let again = b.offer("ann", "d", "same", 2000).unwrap();
    assert_eq!(first, again, "the item keeps its number");
    assert_eq!(texts(&b, "ann"), ["same", "other"]);
}

#[test]
fn an_offer_follows_the_clip_rules_empty_nul_not_text_and_too_big_are_refused_by_name() {
    let b = ClipBook::new();
    assert_eq!(b.offer("ann", "d", "", 0).unwrap_err(), Refusal::Empty);
    assert_eq!(b.offer("ann", "d", "a\u{0}b", 0).unwrap_err(), Refusal::NotText);
    let big = "a".repeat(iyakki_core_api::client::media::MAX_CLIPBOARD + 1);
    assert_eq!(b.offer("ann", "d", &big, 0).unwrap_err(), Refusal::TooBig);
    let ok = "a".repeat(iyakki_core_api::client::media::MAX_CLIPBOARD);
    assert!(b.offer("ann", "d", &ok, 0).is_ok(), "exactly the limit is fine");
    assert_eq!((Refusal::Empty.code(), Refusal::NotText.code(), Refusal::TooBig.code()), ("empty", "not_text", "too_big"));
    assert!(b.list("ann").len() == 1, "a refused offer leaves no trace");
    // a copy on the computer that breaks the rules is just not listed (no one asked for it)
    assert!(b.computer_copied("ann", &big, 0).is_none());
    assert!(b.computer_copied("ann", "", 0).is_none());
}

#[test]
fn applying_an_item_is_not_listed_again_when_the_screen_reports_it_as_a_copy_but_a_later_real_copy_is() {
    let b = ClipBook::new();
    let id = b.offer("ann", "d", "from the phone", 0).unwrap();
    assert_eq!(b.apply("ann", id, 1000).as_deref(), Some("from the phone"));
    // the screen's own copy report of the item just applied: an echo, nothing changes
    assert!(b.computer_copied("ann", "from the phone", 1500).is_none(), "an echo is not a new copy");
    assert_eq!(texts(&b, "ann"), ["from the phone"]);
    // a real copy of something else, then a real copy of the old text, are both listed
    assert!(b.computer_copied("ann", "typed here", 3000).is_some());
    assert!(b.computer_copied("ann", "from the phone", 5000).is_some());
    assert_eq!(texts(&b, "ann"), ["from the phone", "typed here"]);
    // an unknown number applies nothing
    assert!(b.apply("ann", 9999, 6000).is_none());
}

#[test]
fn two_copies_within_a_third_of_a_second_are_both_kept_the_gap_only_stops_an_automatic_storm_on_the_wire() {
    let b = ClipBook::new();
    assert!(b.computer_copied("ann", "one", 0).is_some());
    assert!(b.computer_copied("ann", "two", 10).is_some());
    assert_eq!(texts(&b, "ann"), ["two", "one"]);
}

#[test]
fn a_preview_is_one_short_line_cut_on_a_character_and_the_html_for_the_screen_escapes_markup() {
    assert_eq!(preview("line one\nline two"), "line one line two");
    let long = "é".repeat(200);
    let p = preview(&long);
    assert!(p.chars().count() <= PREVIEW_CHARS + 1 && p.ends_with('…'), "{p}");
    assert_eq!(preview("  padded  "), "padded");
    assert_eq!(html_for_screen("a < b && c > d"), "a &lt; b &amp;&amp; c &gt; d");
    // what the shell reads back is the text
    assert_eq!(iyakki_shared::browsermedia::BrowserMedia::html_as_text(&html_for_screen("a < b && c > d")).trim(), "a < b && c > d");
}

#[test]
fn forgetting_a_person_clears_their_list() {
    let b = ClipBook::new();
    b.offer("ann", "d", "x", 0).unwrap();
    b.forget("ann");
    assert!(b.list("ann").is_empty());
}
