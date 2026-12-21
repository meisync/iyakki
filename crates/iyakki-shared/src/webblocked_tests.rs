//! KI-50800: one classification of "this site blocks automated readers" for web_search, web_fetch, web_research and web_feed.

use super::*;

#[test]
fn refusal_statuses_are_blocked_and_the_others_are_not() {
    for (status, reason) in [(401, BlockReason::SignInOrRefused), (403, BlockReason::SignInOrRefused), (429, BlockReason::RateLimited), (402, BlockReason::Paywall)] {
        let b = classify_status("wsj.com", status, "https://wsj.com/a").unwrap_or_else(|| panic!("{status}"));
        assert_eq!((b.host.as_str(), b.reason), ("wsj.com", reason));
        assert_eq!(b.url, "https://wsj.com/a");
    }
    for status in [200, 404, 410, 451, 500, 503] {
        assert!(classify_status("a.org", status, "https://a.org/").is_none(), "{status}");
    }
}

#[test]
fn a_bot_check_page_is_blocked_but_a_long_story_that_mentions_captcha_is_not() {
    let b = classify_wall("britannica.com", "Just a moment...", "Checking your browser", 20).unwrap();
    assert_eq!(b.reason, BlockReason::BotCheck);
    assert_eq!(b.url, "https://britannica.com/");
    assert_eq!(classify_wall("a.org", "A story", "mentions a captcha in passing", 5000), None);
    assert_eq!(classify_wall("a.org", "News", "plain short page", 10), None);
    assert_eq!(classify_wall("a.org", "x", "Please enable JavaScript", 10).unwrap().reason, BlockReason::NeedsScripts);
}

#[test]
fn a_timeout_or_a_refusing_search_service_is_blocked_a_missing_host_is_not() {
    assert_eq!(classify_net("a.org", "operation timed out").unwrap().reason, BlockReason::TimedOut);
    assert!(classify_net("a.org", "failed to lookup address").is_none());
    assert_eq!(classify_search_error("search engine answered HTTP 429 too many requests").unwrap().reason, BlockReason::RateLimited);
    assert_eq!(classify_search_error("every search engine failed: timed out").unwrap().reason, BlockReason::TimedOut);
    assert!(classify_search_error("missing `query`").is_none());
}

#[test]
fn the_hint_offers_the_visible_session_route_and_forbids_solving_checks_or_typing_passwords() {
    let b = classify_status("wsj.com", 403, "https://www.wsj.com/news/top").unwrap();
    let h = b.hint();
    assert!(h.contains("BLOCKED host=wsj.com"), "{h}");
    assert!(h.contains("browser_handoff_login") && h.contains("https://www.wsj.com/news/top"), "{h}");
    assert!(h.contains("browser_handoff_done") && h.contains("browser_snapshot"), "{h}");
    assert!(h.contains("Never solve a captcha") && h.contains("type a password"), "{h}");
    assert!(h.contains("ask the person first"), "{h}");
    // the text never carries a cookie or a header value
    assert!(!h.to_lowercase().contains("cookie"), "{h}");
    let s = with_hint("wsj.com answered HTTP 403", &b);
    assert!(s.starts_with("wsj.com answered HTTP 403") && s.contains("browser_handoff_login"));
    assert_eq!(with_hint(&s, &b), s, "the hint is added once");
}
