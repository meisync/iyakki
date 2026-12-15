use super::*;

#[test]
fn test_nvidia_key_prefix() {
    assert_eq!(NVIDIA_KEY_PREFIX, "nvapi-");
}

#[test]
fn test_thinking_only_message() {
    assert_eq!(THINKING_ONLY_MESSAGE, "The model only thought and wrote no answer. Try again, lower or turn off the thinking budget in Settings -> Models, or pick another model.");
}

#[test]
fn test_valid_provider_id_valid() {
    assert!(valid_provider_id("valid-id"));
    assert!(valid_provider_id("valid_id"));
    assert!(valid_provider_id("valid123"));
    assert!(valid_provider_id("a"));
}

#[test]
fn test_valid_provider_id_invalid() {
    assert!(!valid_provider_id(""));
    assert!(!valid_provider_id("123invalid"));
    assert!(!valid_provider_id("invalid!"));
    assert!(!valid_provider_id("invalid."));
    assert!(!valid_provider_id("a".repeat(33).as_str()));
}







#[test]
fn test_provider_cfg_validate_no_key_ref() {
    let cfg = ProviderCfg {
        id: "test".into(),
        kind: Kind::Nvidia,
        base_url: None,
        key_ref: None,
        models: vec![],
        default_model: None,
        enabled: true,
        model_kinds: Default::default(),
        native_pdf_output: false,
        plain_http_ack: false,
    };
    assert!(cfg.validate().is_err());
}


#[test]
fn test_model_sees_pictures() {
    assert!(model_sees_pictures("gpt-4o"));
    assert!(model_sees_pictures("claude-3"));
    assert!(!model_sees_pictures("gpt-3.5"));
    assert!(model_sees_pictures("llava-vision"));
}

#[test]
fn test_note_vision_models() {
    note_vision_models(&["custom-vision".into()]);
    assert!(vision_models().lock().unwrap().contains("custom-vision"));
}

/// D-SECR-6 (R-6): a provider key is never sent over plain http to another computer; https and a loopback http (a local model) are fine.
#[test]
fn a_provider_key_is_refused_over_plain_http_to_a_host_that_is_not_this_computer() {
    let mk = |url: &str, key: Option<&str>| {
        let mut p = ProviderCfg::new("p", Kind::Compat);
        p.base_url = Some(url.into());
        p.key_ref = key.map(str::to_string);
        p
    };
    for url in ["http://example.org/v1", "http://192.168.1.5:8000/v1", "http://gpu.example:13305", "http://10.example.com/v1", "http://localhost.evil.com/v1", "http://127.0.0.1.evil.com/v1"] {
        let e = mk(url, Some("vault:k")).validate().unwrap_err();
        assert!(e.contains("https") && e.contains("key"), "{url}: {e}");
    }
    for url in ["https://example.org/v1", "http://localhost:11434/v1", "http://127.0.0.1:8000/v1", "http://127.1.2.3/v1", "http://[::1]:8000/v1", "http://sub.localhost/v1"] {
        assert!(mk(url, Some("vault:k")).validate().is_ok(), "{url}");
    }
    // no key, no secret on the wire: a plain http model server on the network is as before
    assert!(mk("http://192.168.1.5:8000/v1", None).validate().is_ok());
}

// ---- D-SECR-6 addendum (2026-12-12): plain http with a key on the home network, only after the person's consent ----

fn keyed(url: &str) -> ProviderCfg {
    let mut p = ProviderCfg::new("home", Kind::Compat);
    p.base_url = Some(url.into());
    p.key_ref = Some("vault:home-key".into());
    p
}

#[test]
fn home_network_hosts_are_parsed_not_prefix_matched() {
    for h in ["10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.5", "169.254.10.10", "fc00::1", "fd12:3456::9", "gpu.local", "GPU.LOCAL", "box.local."] {
        assert!(host_is_home_network(h), "{h}");
    }
    for h in ["8.8.8.8", "172.32.0.1", "172.15.0.1", "11.0.0.1", "192.169.1.1", "2001:db8::1", "example.org", "10.example.com", "192.168.1.5.evil.com", "local", "evil.local.com", "gpu.localhost.example"] {
        assert!(!host_is_home_network(h), "{h}");
    }
}

#[test]
fn a_public_host_is_refused_even_with_the_flag() {
    for url in ["http://example.org/v1", "http://8.8.8.8:8000/v1", "http://172.32.0.1/v1", "http://10.example.com/v1", "http://192.168.1.5.evil.com/v1"] {
        let mut p = keyed(url);
        p.plain_http_ack = true;
        let e = p.validate().unwrap_err();
        assert!(e.contains("https") && e.contains("key"), "{url}: {e}");
        assert!(!p.plain_http_consent_needed(), "{url}: no card for a public host");
        let mut q = keyed(url);
        assert!(q.save_check(None, true).is_err() && !q.plain_http_ack, "{url}: consent does not help a public host");
    }
}

#[test]
fn a_home_host_is_refused_without_the_flag_and_asks_for_consent() {
    for url in ["http://192.168.1.5:8000/v1", "http://10.0.0.2/v1", "http://172.20.1.1/v1", "http://169.254.1.1/v1", "http://[fd00::5]:8000/v1", "http://gpu.local:13305"] {
        let p = keyed(url);
        let e = p.validate().unwrap_err();
        assert!(e.contains("https"), "{url}: {e}");
        assert!(p.plain_http_consent_needed(), "{url}");
        let mut q = keyed(url);
        assert!(q.save_check(None, false).is_err() && !q.plain_http_ack, "{url}: Cancel saves nothing and sets nothing");
    }
}

#[test]
fn a_home_host_is_accepted_with_the_flag() {
    let mut p = keyed("http://192.168.1.5:8000/v1");
    p.plain_http_ack = true;
    assert!(p.validate().is_ok());
    assert!(!p.plain_http_consent_needed());
    let mut q = keyed("http://gpu.local:13305");
    assert!(q.save_check(None, true).is_ok() && q.plain_http_ack, "Allow saves with the flag");
}

#[test]
fn the_flag_is_not_needed_for_https_localhost_or_no_key() {
    assert!(keyed("https://192.168.1.5/v1").validate().is_ok());
    assert!(keyed("http://localhost:11434/v1").validate().is_ok());
    let mut p = keyed("http://192.168.1.5/v1");
    p.key_ref = None;
    assert!(p.validate().is_ok() && !p.plain_http_consent_needed());
    // the flag never lingers where it is not used
    let mut q = keyed("https://example.org/v1");
    q.plain_http_ack = true;
    assert!(q.save_check(None, true).is_ok() && !q.plain_http_ack);
}

#[test]
fn an_older_config_loads_with_the_flag_false_and_false_is_not_written() {
    let old = r#"{"id":"x","kind":"compat","base_url":"http://192.168.1.5/v1","key_ref":"vault:k"}"#;
    let p: ProviderCfg = serde_json::from_str(old).unwrap();
    assert!(!p.plain_http_ack && p.validate().is_err());
    assert!(!serde_json::to_string(&p).unwrap().contains("plain_http_ack"));
    let mut q = p.clone();
    q.plain_http_ack = true;
    let back: ProviderCfg = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
    assert!(back.plain_http_ack);
}

#[test]
fn changing_the_base_url_after_consent_clears_the_flag() {
    let mut first = keyed("http://192.168.1.5:8000/v1");
    first.save_check(None, true).unwrap();
    assert!(first.plain_http_ack);
    // the same address (a rename of the model, a trailing slash): the flag stays
    let mut same = first.clone();
    same.base_url = Some("http://192.168.1.5:8000/v1/".into());
    same.default_model = Some("m".into());
    assert!(same.save_check(Some(&first), false).is_ok() && same.plain_http_ack);
    // another home address: consent was for the old server, so the person is asked again
    let mut moved = first.clone();
    moved.base_url = Some("http://192.168.1.99:8000/v1".into());
    let e = moved.save_check(Some(&first), false).unwrap_err();
    assert!(e.contains("https") && !moved.plain_http_ack, "{e}");
    assert!(moved.plain_http_consent_needed());
    // a redirect-like host change to a public name is refused outright
    let mut away = first.clone();
    away.base_url = Some("http://example.org/v1".into());
    assert!(away.save_check(Some(&first), false).is_err() && !away.plain_http_ack);
    // a stored flag cannot be carried over by editing the config by hand to a public host
    let mut hand = keyed("http://example.org/v1");
    hand.plain_http_ack = true;
    assert!(hand.validate().is_err());
}

#[test]
fn the_card_says_in_plain_words_the_key_travels_unencrypted() {
    let (title, body) = keyed("http://192.168.1.5:8000/v1").plain_http_card();
    assert!(title.contains("home"), "{title}");
    for w in ["192.168.1.5", "home", "unencrypted", "Allow", "Cancel", "key"] {
        assert!(body.contains(w), "{w}: {body}");
    }
}

#[test]
fn the_audit_line_names_the_provider_and_never_the_key() {
    let mut p = keyed("http://192.168.1.5:8000/v1");
    p.key_ref = Some("vault:SECRET-HOME-KEY-123".into());
    let detail = p.plain_http_audit_detail();
    assert!(detail.contains("home") && detail.contains("192.168.1.5"), "{detail}");
    assert!(!detail.contains("SECRET") && !detail.contains("vault:") && !PLAIN_HTTP_AUDIT_ACTION.contains("SECRET"));
}

#[test]
fn the_settings_store_never_grants_the_flag_by_itself() {
    let mut st = crate::settings::Settings::default();
    let mut p = keyed("http://192.168.1.5:8000/v1");
    p.plain_http_ack = true;
    // a plain upsert (a chat tool, the dev path, a whole-settings write) cannot set the acknowledgement
    st.put_provider(p.clone());
    assert!(!st.provider("home").unwrap().plain_http_ack);
    // the save after Allow can
    st.put_provider_consented(p.clone());
    assert!(st.provider("home").unwrap().plain_http_ack);
    // a later edit keeps it for the same address and loses it for another
    let mut again = p.clone();
    again.default_model = Some("m".into());
    st.put_provider(again);
    assert!(st.provider("home").unwrap().plain_http_ack);
    let mut moved = p;
    moved.base_url = Some("http://192.168.1.77:8000/v1".into());
    st.put_provider(moved);
    assert!(!st.provider("home").unwrap().plain_http_ack);
}
