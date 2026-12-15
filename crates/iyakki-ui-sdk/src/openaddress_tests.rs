use super::*;

fn link(url: &str, web: bool) -> DialogLink {
    DialogLink { url: url.into(), text: "the guide".into(), web, deceptive: false }
}

#[test]
fn a_web_link_asks_the_core_and_shows_its_card_and_opens_nothing_until_the_yes() {
    let port = MemOpenAddress::new();
    let mut p = port.clone();
    let mut o = LinkOpener::new("widgets", 500);
    assert!(o.dialog().is_none());
    assert_eq!(o.link(&mut p, &link("https://example.org/guide", true)), None);
    assert_eq!(port.asked(), [("widgets".to_string(), "https://example.org/guide".to_string())]);
    let d = o.dialog().expect("the card is a dialog");
    assert!(d.message.contains("widgets") && d.message.contains("https://example.org/guide"), "{}", d.message);
    assert!(port.opened().is_empty(), "nothing opens before the answer");
}

#[test]
fn only_a_yes_opens_the_address_the_core_gave_back_once() {
    let port = MemOpenAddress::new();
    let mut p = port.clone();
    let mut o = LinkOpener::new("widgets", 500);
    o.link(&mut p, &link("https://example.org/a", true));
    // the main button of a confirm dialog is Button(1)
    assert_eq!(o.answered(&mut p, DialogEvent::Button(1)), Some("Opened https://example.org/a in your Browser.".to_string()));
    assert_eq!(port.opened(), ["https://example.org/a"]);
    assert!(o.dialog().is_none(), "the card is gone");
    assert_eq!(o.answered(&mut p, DialogEvent::Button(1)), None, "a second answer opens nothing");
    assert_eq!(port.opened().len(), 1);
}

#[test]
fn a_no_or_esc_answers_no_to_the_core_and_opens_nothing() {
    for ev in [DialogEvent::Button(0), DialogEvent::Cancel] {
        let port = MemOpenAddress::new();
        let mut p = port.clone();
        let mut o = LinkOpener::new("widgets", 500);
        o.link(&mut p, &link("https://example.org/a", true));
        assert_eq!(o.answered(&mut p, ev), Some("Not opened.".to_string()));
        assert_eq!(port.answers(), [("m1".to_string(), false)]);
        assert!(port.opened().is_empty() && o.dialog().is_none());
    }
    // an event that is not an answer (a key that moved the focus) keeps the card
    let port = MemOpenAddress::new();
    let mut p = port.clone();
    let mut o = LinkOpener::new("widgets", 500);
    o.link(&mut p, &link("https://example.org/a", true));
    assert_eq!(o.answered(&mut p, DialogEvent::None), None);
    assert!(o.dialog().is_some() && port.answers().is_empty());
}

#[test]
fn a_link_that_is_not_a_web_address_is_refused_without_asking_and_a_refusal_of_the_core_is_shown() {
    let port = MemOpenAddress::new();
    let mut p = port.clone();
    let mut o = LinkOpener::new("widgets", 500);
    let said = o.link(&mut p, &link("javascript:alert(1)", false)).unwrap();
    assert!(said.contains("not a web address"), "{said}");
    assert!(port.asked().is_empty() && o.dialog().is_none(), "the core was not even asked");
    port.fail_next("only http and https addresses are opened");
    let said = o.link(&mut p, &link("https://example.org/", true)).unwrap();
    assert!(said.contains("only http and https"), "{said}");
    assert!(o.dialog().is_none() && port.opened().is_empty());
}

#[test]
fn a_new_link_while_a_card_waits_turns_the_old_one_down_first() {
    let port = MemOpenAddress::new();
    let mut p = port.clone();
    let mut o = LinkOpener::new("widgets", 500);
    o.link(&mut p, &link("https://example.org/a", true));
    o.link(&mut p, &link("https://example.org/b", true));
    assert_eq!(port.answers(), [("m1".to_string(), false)], "the first was answered no");
    assert!(o.dialog().unwrap().message.contains("https://example.org/b"));
    assert!(port.opened().is_empty());
}
