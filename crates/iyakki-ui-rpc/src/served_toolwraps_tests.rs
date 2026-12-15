use super::*;

fn words() -> Value {
    json!({"archive": "/home/ann/root.tar.gz", "name": "My app", "port": 8080, "licence": "MIT", "command": ["/usr/bin/myapp", "--serve"]})
}

#[test]
fn the_words_of_the_screen_are_checked_and_the_tool_gets_only_those_words() {
    let w = Words::from_args(&words()).unwrap();
    let t = w.tool_args();
    assert_eq!(t["name"], "My app");
    assert!(t.get("tag").is_none() && t.as_object().unwrap().len() == 5, "{t}");
    for (k, v) in [
        ("archive", json!("")),
        ("archive", json!("/a\0b")),
        ("archive", json!("x".repeat(MAX_PATH + 1))),
        ("name", json!("")),
        ("name", json!("a\nb")),
        ("licence", json!("M\u{7}IT")),
        ("port", json!("80")),
        ("command", json!([])),
        ("command", json!(["/a", 5])),
        ("command", json!(vec!["/a"; MAX_ITEMS + 1])),
        ("command", json!(["/a\0"])),
        ("command", json!(["x".repeat(MAX_ITEM + 1)])),
    ] {
        let mut a = words();
        a[k] = v.clone();
        assert!(Words::from_args(&a).is_err(), "{k}={v}");
    }
}

#[test]
fn a_card_token_is_used_once_for_the_same_account_and_the_same_words() {
    let now = Instant::now();
    let mut c = Cards::default();
    let key = Words::from_args(&words()).unwrap().key();
    let t = c.issue("ann", &key, "tok1".into(), now);
    assert!(!c.take("bob", &key, &t, now), "another account used the card");
    assert!(!c.take("ann", "other words", &t, now), "other words used the card");
    assert!(!c.take("ann", &key, "", now), "an empty token passed");
    assert!(!c.take("ann", &key, "tok2", now), "a wrong token passed");
    assert!(c.take("ann", &key, &t, now), "the right token was refused");
    assert!(!c.take("ann", &key, &t, now), "the token worked twice");
}

#[test]
fn a_card_token_expires_and_a_second_card_for_the_same_words_replaces_the_first() {
    let now = Instant::now();
    let mut c = Cards::default();
    let t = c.issue("ann", "k", "old".into(), now);
    assert!(!c.take("ann", "k", &t, now + TOKEN_LIFE), "an expired token passed");
    let first = c.issue("ann", "k", "one".into(), now);
    let second = c.issue("ann", "k", "two".into(), now);
    assert!(!c.take("ann", "k", &first, now), "the replaced card still worked");
    assert!(c.take("ann", "k", &second, now));
}

#[test]
fn only_a_few_cards_wait_and_the_oldest_goes_first() {
    let now = Instant::now();
    let mut c = Cards::default();
    for i in 0..(MAX_PENDING + 2) {
        c.issue("ann", &format!("k{i}"), format!("t{i}"), now);
    }
    assert!(c.0.len() <= MAX_PENDING);
    assert!(!c.take("ann", "k0", "t0", now), "the oldest card was kept");
    assert!(c.take("ann", &format!("k{}", MAX_PENDING + 1), &format!("t{}", MAX_PENDING + 1), now));
}

#[test]
fn tokens_are_32_hex_characters_and_differ() {
    let (a, b) = (new_token().unwrap(), new_token().unwrap());
    assert_eq!(a.len(), 32);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(a, b);
}

#[test]
fn the_refusing_tool_refuses_the_image_tool_in_words_and_never_calls_it() {
    let t = RefusingToolWraps("this core does not serve it".into()).linux_appimage_tools(Arc::new(iyakki_shared::agent::NoTools), Arc::new(()), iyakki_sec::policy::Role::User.template(), "ann".into(), Arc::new(|_, _| {}));
    assert_eq!(t.refusal(TOOL, &words()).as_deref(), Some("this core does not serve it"));
    assert_eq!(t.call(TOOL, &words()), Err("this core does not serve it".into()));
    assert!(t.preview(TOOL, &words()).is_none());
    assert!(!t.pre_approved(TOOL) && !t.approved_always(TOOL));
}
