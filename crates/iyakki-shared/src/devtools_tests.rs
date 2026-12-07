use super::*;

fn line(fields: &[&str]) -> String {
    fields.join(&SEP.to_string())
}

#[test]
fn level_word_is_error_or_warning() {
    assert_eq!(Level::Error.word(), "error");
    assert_eq!(Level::Warn.word(), "warning");
}

#[test]
fn secret_key_matches_known_words_case_insensitively() {
    assert!(secret_key("Password"));
    assert!(secret_key("X-Session-ID"));
    assert!(secret_key("api_key"));
    assert!(!secret_key("username"));
    assert!(!secret_key("count"));
}

#[test]
fn looks_secret_short_or_path_is_not_secret() {
    assert!(!looks_secret("short"));
    assert!(!looks_secret("/var/lib/iyakki/docs/0123456789abcdef"));
}

#[test]
fn looks_secret_hex_of_32_chars_is_secret() {
    assert!(looks_secret("0123456789abcdef0123456789abcdef"));
}

#[test]
fn looks_secret_jwt_is_secret() {
    assert!(looks_secret("eyJhbGciOi.payload"));
}

#[test]
fn looks_secret_plain_letters_are_not_secret() {
    assert!(!looks_secret("abcdefghijklmnopqrstuvwxyz"));
    assert!(!looks_secret("Promise.resolve_something"));
}

#[test]
fn looks_secret_long_word_with_digits_is_secret() {
    assert!(looks_secret("abc123def456ghi78901"));
    assert!(!looks_secret("abc123def456ghi78"));
}

#[test]
fn cut_chars_keeps_short_text() {
    assert_eq!(cut_chars("hello", 10), "hello");
}

#[test]
fn cut_chars_adds_ellipsis_when_too_long() {
    assert_eq!(cut_chars("hello world", 5), "hell\u{2026}");
}

#[test]
fn cut_chars_drops_control_characters_but_keeps_spaces() {
    assert_eq!(cut_chars("a\u{1}b c", 10), "ab c");
}

#[test]
fn scrub_url_drops_user_info_query_and_fragment() {
    assert_eq!(scrub_url("https://User:pw@Example.COM:8080/a/b?x=1#f"), "https://example.com:8080/a/b");
}

#[test]
fn scrub_url_host_only() {
    assert_eq!(scrub_url("https://h.example"), "https://h.example");
}

#[test]
fn scrub_url_redacts_token_like_segment() {
    assert_eq!(scrub_url("https://h.example/api/0123456789abcdef0123456789abcdef/x"), "https://h.example/api/<redacted>/x");
}

#[test]
fn scrub_url_drops_path_parameters() {
    assert_eq!(scrub_url("https://h.example/p;jsessionid=abc"), "https://h.example/p");
}

#[test]
fn scrub_url_data_blob_and_javascript_become_words() {
    assert_eq!(scrub_url("data:text/plain,hi"), "data: URL");
    assert_eq!(scrub_url("blob:https://h.example/x"), "blob: URL");
    assert_eq!(scrub_url("javascript:void(0)"), "javascript: URL");
}

#[test]
fn scrub_url_other_scheme_keeps_only_scheme() {
    assert_eq!(scrub_url("ftp2://x/y"), "ftp2:");
}

#[test]
fn scrub_url_empty_and_not_an_address() {
    assert_eq!(scrub_url(""), "");
    assert_eq!(scrub_url("notaurl"), "(not an address)");
}

#[test]
fn scrub_text_redacts_secret_key_value() {
    assert_eq!(scrub_text("token=abc"), "token=<redacted>");
}

#[test]
fn scrub_text_keeps_harmless_pair() {
    assert_eq!(scrub_text("count=5"), "count=5");
}

#[test]
fn scrub_text_redacts_word_after_bearer() {
    assert_eq!(scrub_text("Bearer abc123"), "Bearer <redacted>");
}

#[test]
fn scrub_text_collapses_plain_words() {
    assert_eq!(scrub_text("hello   world"), "hello world");
}

#[test]
fn scrub_text_scrubs_url_and_keeps_trailing_punctuation() {
    assert_eq!(scrub_text("see https://h.example/a?q=1."), "see https://h.example/a.");
}

#[test]
fn scrub_text_redacts_token_shaped_word() {
    assert_eq!(scrub_text("key 0123456789abcdef0123456789abcdef end"), "key <redacted> end");
}

#[test]
fn scrub_text_is_cut_to_max_text() {
    let out = scrub_text(&"x".repeat(400));
    assert_eq!(out.chars().count(), MAX_TEXT);
    assert!(out.ends_with('\u{2026}'));
}

#[test]
fn num_parses_trimmed_and_defaults_to_zero() {
    assert_eq!(num("  42 "), 42);
    assert_eq!(num("x"), 0);
    assert_eq!(num("-1"), 0);
}

#[test]
fn word_keeps_safe_characters_only() {
    assert_eq!(word("ab$c d-e_f", 8), "abc d-e_");
    assert_eq!(word("  hi  ", 10), "hi");
}

#[test]
fn parse_line_failed_event() {
    let l = line(&["F", "get", "500", "1", "https://h.example/x", "boom"]);
    assert_eq!(
        parse_line(&l),
        Some(DevEvent::Failed { method: "GET".into(), status: 500, ms: 1, url: "https://h.example/x".into(), error: "boom".into() })
    );
}

#[test]
fn parse_line_failed_status_is_capped_at_999() {
    let l = line(&["F", "POST", "1500", "0", "https://h.example/", ""]);
    match parse_line(&l) {
        Some(DevEvent::Failed { status, .. }) => assert_eq!(status, 999),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parse_line_failed_without_url_is_rejected() {
    assert_eq!(parse_line(&line(&["F", "GET", "500", "1", "", "boom"])), None);
}

#[test]
fn parse_line_slow_resource() {
    let l = line(&["R", "script", "2048", "15", "https://h.example/app.js", ""]);
    assert_eq!(parse_line(&l), Some(DevEvent::Slow { kind: "script".into(), bytes: 2048, ms: 15, url: "https://h.example/app.js".into() }));
}

#[test]
fn parse_line_console_warning_and_error() {
    let w = line(&["C", "warning", "3", "4", "https://h.example/main.js", "ok"]);
    assert_eq!(parse_line(&w), Some(DevEvent::Console { level: Level::Warn, line: 3, col: 4, source: "https://h.example/main.js".into(), text: "ok".into() }));
    let e = line(&["C", "error", "1", "2", "", "bad"]);
    assert_eq!(parse_line(&e), Some(DevEvent::Console { level: Level::Error, line: 1, col: 2, source: "".into(), text: "bad".into() }));
}

#[test]
fn parse_line_console_unknown_level_is_rejected() {
    assert_eq!(parse_line(&line(&["C", "info", "1", "2", "", "x"])), None);
}

#[test]
fn parse_line_page_timings() {
    let l = line(&["P", "12", "30", "99", "https://h.example/", ""]);
    assert_eq!(parse_line(&l), Some(DevEvent::Page { response_ms: 12, dcl_ms: 30, load_ms: 99, url: "https://h.example/".into() }));
}

#[test]
fn parse_line_rejects_unknown_tag_wrong_field_count_and_too_long() {
    assert_eq!(parse_line(&line(&["X", "1", "2", "3", "4", "5"])), None);
    assert_eq!(parse_line(&line(&["P", "1", "2", "3", "4"])), None);
    assert_eq!(parse_line(&line(&["P", "1", "2", "3", "4", "5", "6"])), None);
    let long = format!("P{s}1{s}2{s}3{s}{}{s}", "a".repeat(1300), s = SEP);
    assert_eq!(parse_line(&long), None);
}

#[test]
fn ring_drops_oldest_when_full() {
    let mut r = Ring::new(2);
    r.push(1);
    r.push(2);
    r.push(3);
    assert_eq!(r.len(), 2);
    assert_eq!(r.iter().copied().collect::<Vec<i32>>(), vec![2, 3]);
}

#[test]
fn ring_capacity_is_at_least_one() {
    let mut r = Ring::new(0);
    assert!(r.is_empty());
    r.push("a");
    r.push("b");
    assert_eq!(r.len(), 1);
    assert_eq!(r.iter().next(), Some(&"b"));
}

#[test]
fn ring_clear_empties() {
    let mut r = Ring::new(3);
    r.push(7);
    r.clear();
    assert_eq!(r.len(), 0);
    assert!(r.is_empty());
}

#[test]
fn scope_from_args_all_pages_wins() {
    assert_eq!(Scope::from_args(&json!({"all_pages": true, "page": "/x"})), Scope::All);
}

#[test]
fn scope_from_args_trimmed_page() {
    assert_eq!(Scope::from_args(&json!({"page": "  /x  "})), Scope::Page("/x".into()));
}

#[test]
fn scope_from_args_blank_page_is_current() {
    assert_eq!(Scope::from_args(&json!({"page": "   "})), Scope::Current);
    assert_eq!(Scope::from_args(&json!({})), Scope::Current);
}

#[test]
fn scope_from_args_page_is_cut_to_120_chars() {
    let long = "p".repeat(200);
    assert_eq!(Scope::from_args(&json!({ "page": long })), Scope::Page("p".repeat(120)));
}

#[test]
fn devtools_constants() {
    assert_eq!(MAX_LINE, 1200);
    assert_eq!(SEP, '\u{1f}');
    assert_eq!(SECRET_KEYS.len(), 16);
}
