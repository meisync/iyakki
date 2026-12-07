use super::*;
use crate::canvas::Canvas;
use crate::geom::Rect;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn escaping_keeps_plain_letters_digits_and_dot_underscore_dash() {
    assert_eq!(esc("Az09._-"), "Az09._-");
}

#[test]
fn escaping_writes_every_other_byte_as_percent_and_two_upper_hex_digits() {
    assert_eq!(esc("a b"), "a%20b");
    assert_eq!(esc("~"), "%7E");
    assert_eq!(esc("a/b"), "a%2Fb");
    assert_eq!(esc("\u{e9}"), "%C3%A9");
}

#[test]
fn an_empty_string_escapes_to_a_single_tilde() {
    assert_eq!(esc(""), "~");
}

#[test]
fn unescaping_reverses_escaping_for_text_that_includes_percent_and_unicode() {
    for s in ["héllo wörld/%", "a b~c", "", "plain-text_1.2"] {
        let e = esc(s);
        assert_eq!(unesc(&e, 1), Ok(s.to_string()), "input {s:?}");
    }
}

#[test]
fn unescaping_a_lone_tilde_is_the_empty_string() {
    assert_eq!(unesc("~", 3), Ok(String::new()));
}

#[test]
fn unescaping_a_truncated_escape_names_the_line() {
    assert_eq!(unesc("a%2", 4), Err("line 4: bad escape".to_string()));
}

#[test]
fn unescaping_a_non_hex_escape_names_the_line() {
    assert_eq!(unesc("%zz", 2), Err("line 2: bad escape".to_string()));
}

#[test]
fn unescaping_bytes_that_are_not_utf8_is_refused() {
    assert_eq!(unesc("%FF", 5), Err("line 5: text is not UTF-8".to_string()));
}

#[test]
fn base64_encodes_the_standard_examples_with_padding() {
    assert_eq!(b64_encode(b""), "");
    assert_eq!(b64_encode(b"f"), "Zg==");
    assert_eq!(b64_encode(b"fo"), "Zm8=");
    assert_eq!(b64_encode(b"foo"), "Zm9v");
    assert_eq!(b64_encode(b"foob"), "Zm9vYg==");
    assert_eq!(b64_encode(b"foobar"), "Zm9vYmFy");
}

#[test]
fn base64_decodes_the_standard_examples() {
    assert_eq!(b64_decode(""), Some(vec![]));
    assert_eq!(b64_decode("Zg=="), Some(b"f".to_vec()));
    assert_eq!(b64_decode("Zm8="), Some(b"fo".to_vec()));
    assert_eq!(b64_decode("Zm9vYmFy"), Some(b"foobar".to_vec()));
}

#[test]
fn base64_round_trips_every_byte_value() {
    let all: Vec<u8> = (0..=255u8).collect();
    for n in 0..all.len() {
        let slice = &all[..n];
        assert_eq!(b64_decode(&b64_encode(slice)), Some(slice.to_vec()), "length {n}");
    }
}

#[test]
fn base64_refuses_a_length_that_is_not_a_multiple_of_four() {
    assert_eq!(b64_decode("Zg"), None);
    assert_eq!(b64_decode("Zm9vY"), None);
}

#[test]
fn base64_refuses_a_character_outside_the_alphabet() {
    assert_eq!(b64_decode("Zm9!"), None);
    assert_eq!(b64_decode("Zg=a"), None);
}

#[test]
fn base64_refuses_more_than_two_padding_signs_or_padding_before_the_end() {
    assert_eq!(b64_decode("Z==="), None);
    assert_eq!(b64_decode("Zg==Zm9v"), None);
}

#[test]
fn an_advance_table_starts_empty_and_counts_its_letters() {
    let mut t = AdvanceTable::new();
    assert!(t.is_empty());
    t.put(TextStyle::Regular, 'a', 10.0, 6.0);
    assert_eq!(t.len(), 1);
    assert!(!t.is_empty());
}

#[test]
fn an_advance_table_scales_the_advance_to_the_size_asked_for() {
    let mut t = AdvanceTable::new();
    t.put(TextStyle::Regular, 'a', 10.0, 6.0);
    t.put(TextStyle::Regular, 'b', 10.0, 5.0);
    assert!(close(t.width(20.0, "ab", TextStyle::Regular), 22.0));
    assert!(close(t.width(10.0, "", TextStyle::Regular), 0.0));
}

#[test]
fn an_advance_table_ignores_bad_sizes_and_advances() {
    let mut t = AdvanceTable::new();
    t.put(TextStyle::Regular, 'a', 0.0, 6.0);
    t.put(TextStyle::Regular, 'b', -10.0, 6.0);
    t.put(TextStyle::Regular, 'c', 10.0, -1.0);
    t.put(TextStyle::Regular, 'd', f32::NAN, 6.0);
    t.put(TextStyle::Regular, 'e', 10.0, f32::INFINITY);
    assert_eq!(t.len(), 0);
}

#[test]
fn an_advance_table_keeps_styles_apart() {
    let mut t = AdvanceTable::new();
    t.put(TextStyle::Regular, 'a', 10.0, 6.0);
    t.put(TextStyle::Bold, 'a', 10.0, 8.0);
    assert_eq!(t.len(), 2);
    assert!(close(t.width(10.0, "a", TextStyle::Regular), 6.0));
    assert!(close(t.width(10.0, "a", TextStyle::Bold), 8.0));
}

#[test]
fn an_advance_table_turned_into_a_measure_gives_the_same_widths() {
    let mut t = AdvanceTable::new();
    t.put(TextStyle::Mono, 'm', 10.0, 7.0);
    let mut measure = t.into_measure();
    assert!(close(measure(10.0, "mm", TextStyle::Mono), 14.0));
    assert!(close(measure(20.0, "m", TextStyle::Mono), 14.0));
}

#[test]
fn tracking_adds_nothing_when_it_is_zero_or_negative() {
    assert_eq!(tracking_extra(0.0, 10.0, "abc"), 0.0);
    assert_eq!(tracking_extra(-0.5, 10.0, "abc"), 0.0);
}

#[test]
fn tracking_adds_a_fraction_of_the_size_after_each_latin_letter() {
    assert!(close(tracking_extra(0.1, 10.0, "abc"), 3.0));
    assert!(close(tracking_extra(0.1, 10.0, ""), 0.0));
}

#[test]
fn a_list_canvas_records_a_rectangle_as_a_rect_op_at_its_size() {
    let mut c = ListCanvas::new(100.0, 50.0);
    c.rect(Rect::new(1.0, 2.0, 3.0, 4.0), [1, 2, 3, 4]);
    let d = c.finish();
    assert_eq!((d.width, d.height), (100.0, 50.0));
    assert_eq!(d.ops, vec![Op::Rect(Rect::new(1.0, 2.0, 3.0, 4.0), [1, 2, 3, 4])]);
}

#[test]
fn a_list_canvas_keeps_the_text_it_was_given_in_order() {
    let mut c = ListCanvas::new(100.0, 50.0);
    c.text(0.0, 0.0, 12.0, [0, 0, 0, 255], "one", TextStyle::Regular);
    c.text(0.0, 20.0, 12.0, [0, 0, 0, 255], "two", TextStyle::Regular);
    let d = c.finish();
    assert_eq!(d.texts(), vec!["one", "two"]);
}

#[test]
fn a_display_list_round_trips_through_its_text_form() {
    let mut c = ListCanvas::new(100.0, 50.0);
    c.rect(Rect::new(0.0, 0.0, 10.0, 10.0), [255, 0, 0, 255]);
    c.text(1.0, 2.0, 12.0, [0, 0, 0, 255], "hi there", TextStyle::Regular);
    let d = c.finish();
    let parsed = DisplayList::parse(&d.to_text()).unwrap();
    assert_eq!(parsed, d);
}

#[test]
fn a_display_list_with_a_bad_colour_is_refused_with_its_line() {
    let text = format!("{MAGIC} 1 100 50\nrect 0 0 1 1 zzzz\n");
    let err = DisplayList::parse(&text).unwrap_err();
    assert_eq!(err, "line 2: bad colour 'zzzz'");
}

#[test]
fn a_display_list_must_start_with_its_magic_word() {
    assert_eq!(DisplayList::parse(""), Err("empty display list".to_string()));
    assert_eq!(DisplayList::parse("nope 1 100 50"), Err("not a display list".to_string()));
}

#[test]
fn a_display_list_from_a_newer_version_is_refused() {
    let text = format!("{MAGIC} {} 100 50\n", DISPLAY_LIST_VERSION + 1);
    assert_eq!(DisplayList::parse(&text), Err(format!("display list version {} is newer than {DISPLAY_LIST_VERSION}", DISPLAY_LIST_VERSION + 1)));
}
