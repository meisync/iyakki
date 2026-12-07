use super::*;

#[test]
fn only_http_and_https_with_a_host_pass_and_the_host_is_read_in_lower_case() {
    let c = check_address("https://Example.ORG/guide?a=1#top").unwrap();
    assert_eq!((c.address.as_str(), c.host.as_str(), c.warn), ("https://Example.ORG/guide?a=1#top", "example.org", false));
    assert_eq!(check_address("HTTP://example.org:8080/x").unwrap().host, "example.org");
    for bad in ["javascript:alert(1)", "data:text/html,hi", "file:///etc/passwd", "ftp://example.org/", "about:blank", "intent://x#Intent;end", "view-source:https://a.b/", "//example.org/", "example.org", "mailto:a@b.c", "tel:123", "blob:https://a.b/x"] {
        assert!(check_address(bad).is_err(), "{bad} must be refused");
    }
    assert!(check_address("https://").unwrap_err().contains("host"));
    assert!(check_address("https:///path").unwrap_err().contains("host"));
}

#[test]
fn length_characters_user_names_backslashes_and_odd_ports_are_refused() {
    let long = format!("https://example.org/{}", "a".repeat(MAX_ADDRESS));
    assert!(check_address(&long).unwrap_err().contains("long"));
    let exact = format!("https://example.org/{}", "a".repeat(MAX_ADDRESS - "https://example.org/".len()));
    assert_eq!(exact.len(), MAX_ADDRESS);
    assert!(check_address(&exact).is_ok());
    for bad in ["https://exa mple.org/", "https://example.org/a b", " https://example.org/", "https://example.org/\n", "https://example.org/\u{202e}x", "https://exämple.org/", "https://example.org/é", "https://user:pw@example.org/", "https://example.org@evil.org/", "https://example.org\\@evil.org/", "https://example.org\\x", "https://example.org:0/", "https://example.org:99999/", "https://example.org:80a/", "https://-example.org/", "https://example..org/", "https://exa_mple.org/", "https://[::1]/", "https://a.b/\u{0}"] {
        assert!(check_address(bad).is_err(), "{bad:?} must be refused");
    }
    assert!(check_address("https://localhost:3000/x").is_ok());
}

#[test]
fn a_punycode_name_or_a_bare_number_is_allowed_but_flagged_for_a_second_look() {
    assert!(check_address("https://xn--pple-43d.com/").unwrap().warn, "an international name written in punycode");
    assert!(check_address("http://192.168.0.10/admin").unwrap().warn, "a bare number address");
    assert!(!check_address("https://example.org/").unwrap().warn);
}

#[test]
fn asking_opens_nothing_and_the_card_says_who_asks_which_address_and_what_to_check() {
    let b = OpenBook::new();
    let c = b.ask("pat", "widgets", "https://example.org/guide", 10).unwrap();
    assert_eq!((c.app.as_str(), c.host.as_str()), ("widgets", "example.org"));
    assert!(c.words.contains("widgets") && c.words.contains("https://example.org/guide") && c.words.contains("example.org"), "{}", c.words);
    assert!(c.words.contains("Open it only if"), "{}", c.words);
    let w = b.ask("pat", "widgets", "http://192.168.0.10/", 11).unwrap();
    assert!(w.warn && w.words.contains("look twice"), "{}", w.words);
}

#[test]
fn a_yes_gives_the_address_once_only_to_the_person_asked_and_a_no_gives_nothing() {
    let b = OpenBook::new();
    let c = b.ask("pat", "widgets", "https://example.org/a", 10).unwrap();
    assert!(b.answer("sam", &c.id, true, 11).unwrap_err().contains("no longer waiting"), "another person cannot answer it");
    assert_eq!(b.answer("pat", &c.id, true, 12).unwrap().as_deref(), Some("https://example.org/a"));
    assert!(b.answer("pat", &c.id, true, 13).is_err(), "one use");
    let d = b.ask("pat", "widgets", "https://example.org/b", 20).unwrap();
    assert_ne!(c.id, d.id);
    assert_eq!(b.answer("pat", &d.id, false, 21).unwrap(), None);
    assert!(b.answer("pat", &d.id, true, 22).is_err(), "a no also uses the request up");
    assert!(b.answer("pat", "nonsense", true, 23).is_err());
}

#[test]
fn an_old_card_is_gone_and_the_waiting_lists_are_bounded_per_app_and_per_person() {
    let b = OpenBook::new();
    let c = b.ask("pat", "widgets", "https://example.org/", 1000).unwrap();
    assert!(b.answer("pat", &c.id, true, 1000 + KEEP_MS + 1).unwrap_err().contains("no longer waiting"), "a card nobody answered in time is gone");
    for i in 0..MAX_PER_APP {
        b.ask("pat", "a", &format!("https://example.org/{i}"), 5000).unwrap();
    }
    assert!(b.ask("pat", "a", "https://example.org/x", 5000).unwrap_err().contains("already has"));
    let mut n = MAX_PER_APP + 1; // the three of `a` and the old card of `widgets`, still in the list until a later ask drops it
    for k in 0.. {
        if n >= MAX_WAITING {
            break;
        }
        b.ask("pat", &format!("app{k}"), "https://example.org/", 5000).unwrap();
        n += 1;
    }
    assert!(b.ask("pat", "zzz", "https://example.org/", 5000).unwrap_err().contains("too many"));
    assert!(b.ask("sam", "a", "https://example.org/", 5000).is_ok(), "another person's list is their own");
    assert!(b.ask("pat", "zzz", "https://example.org/", 5000 + KEEP_MS + 1).is_ok(), "the old ones lapsed");
}

#[test]
fn a_bad_address_or_app_name_puts_nothing_in_the_list_and_the_quiet_default_refuses() {
    let b = OpenBook::new();
    assert!(b.ask("pat", "widgets", "javascript:alert(1)", 1).is_err());
    assert!(b.ask("pat", "Bad App", "https://example.org/", 1).is_err());
    assert!(b.ask("", "widgets", "https://example.org/", 1).is_err());
    for i in 0..MAX_PER_APP {
        assert!(b.ask("pat", "widgets", &format!("https://example.org/{i}"), 1).is_ok(), "the refusals took no room");
    }
    let n = NoOpenAddress;
    assert_eq!(n.ask("pat", "widgets", "https://example.org/", ).unwrap_err(), NO_OPEN_ADDRESS);
    assert_eq!(n.answer("pat", "x", true).unwrap_err(), NO_OPEN_ADDRESS);
}
