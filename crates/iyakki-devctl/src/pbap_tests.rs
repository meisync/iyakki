use super::*;

#[test]
fn a_vcard_gives_the_formatted_name_and_every_number() {
    let t = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Meyer;Anna;;;\r\nFN:Anna Meyer\r\nTEL;CELL:+49 151 123456\r\nTEL;WORK;VOICE:030-111222\r\nEND:VCARD\r\n";
    let c = parse_vcards(t);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "Anna Meyer");
    assert_eq!(c[0].numbers, vec!["+49151123456".to_string(), "030111222".to_string()]);
}

#[test]
fn without_fn_the_n_field_is_turned_into_first_and_last() {
    let c = parse_vcards("BEGIN:VCARD\nVERSION:3.0\nN:Meyer;Anna;;;\nTEL:+1555\nEND:VCARD\n");
    assert_eq!(c[0].name, "Anna Meyer");
}

#[test]
fn folded_lines_are_joined_and_several_cards_are_listed() {
    let t = "BEGIN:VCARD\r\nFN:A very long\r\n  name\r\nTEL:+11\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:Bob\r\nTEL:+22\r\nEND:VCARD\r\n";
    let c = parse_vcards(t);
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].name, "A very long name");
    assert_eq!(c[1].name, "Bob");
}

#[test]
fn a_card_without_a_number_is_skipped_and_the_name_is_cleaned_of_control_characters() {
    let c = parse_vcards("BEGIN:VCARD\nFN:NoNumber\nEND:VCARD\nBEGIN:VCARD\nFN:Ev\u{7}il\u{1b}[2J\nTEL:+3000\nEND:VCARD\n");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "Evil[2J");
}

#[test]
fn the_name_of_a_number_matches_by_the_last_digits_so_a_country_code_does_not_hide_it() {
    let c = parse_vcards("BEGIN:VCARD\nFN:Anna\nTEL:0151 123456\nEND:VCARD\n");
    assert_eq!(name_of(&c, "+49151123456"), Some("Anna".to_string()));
    assert_eq!(name_of(&c, "+49151999999"), None);
    assert_eq!(name_of(&c, ""), None);
}

#[test]
fn the_list_of_cards_is_capped() {
    let mut t = String::new();
    for i in 0..(MAX_CONTACTS + 10) {
        t.push_str(&format!("BEGIN:VCARD\nFN:P{i}\nTEL:+1{i}\nEND:VCARD\n"));
    }
    assert_eq!(parse_vcards(&t).len(), MAX_CONTACTS);
}
