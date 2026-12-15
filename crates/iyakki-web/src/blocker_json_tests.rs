use super::*;
use crate::blocker::{compile_lists, DomainSet, ResType};
use serde_json::json;

fn net(pattern: &str) -> NetRule {
    NetRule { pattern: pattern.into(), left_domain: false, left: false, right: false, exception: false, important: false, types: 0, party: 0, domains: None }
}

fn export_text(text: &str) -> JsonList {
    export(&compile_lists([text]), DEFAULT_LIMIT, false)
}

fn objects(l: &JsonList) -> Vec<serde_json::Value> {
    serde_json::from_str(&l.json).expect("the export is a JSON array")
}

#[test]
fn the_default_limit_is_below_webkits_own_limit() {
    assert_eq!(WEBKIT_MAX_RULES, 150_000);
    assert_eq!(DEFAULT_LIMIT, 100_000);
    assert!(DEFAULT_LIMIT < WEBKIT_MAX_RULES);
}

#[test]
fn json_strings_escape_quotes_backslashes_and_control_characters() {
    let mut out = String::new();
    json_escape("a\"b\\c\n\t\r\u{1}", &mut out);
    assert_eq!(out, r#""a\"b\\c\n\t\r\u0001""#);
}

#[test]
fn json_strings_keep_non_ascii_text_as_it_is() {
    let mut out = String::new();
    json_escape("caf\u{e9}", &mut out);
    assert_eq!(out, "\"caf\u{e9}\"");
}

#[test]
fn a_domain_anchor_becomes_a_host_regex_with_the_separator_class() {
    let mut r = net("ads.example.com^");
    r.left_domain = true;
    assert_eq!(url_filter(&r), Some(r"^[^:]+://+([^:/]+\.)?ads\.example\.com[^a-z0-9_.%-]".to_string()));
}

#[test]
fn start_and_end_anchors_become_caret_and_dollar() {
    let mut r = net("https://x.org/a");
    r.left = true;
    r.right = true;
    assert_eq!(url_filter(&r), Some(r"^https://x\.org/a$".to_string()));
}

#[test]
fn a_wildcard_becomes_any_run_of_characters() {
    assert_eq!(url_filter(&net("/banner*.gif")), Some(r"/banner.*\.gif".to_string()));
}

#[test]
fn regular_expression_metacharacters_are_escaped_one_by_one() {
    assert_eq!(url_filter(&net("[]{}()|+?\\")), Some(r"\[\]\{\}\(\)\|\+\?\\".to_string()));
}

#[test]
fn a_pattern_that_is_not_ascii_has_no_url_filter() {
    assert_eq!(url_filter(&net("caf\u{e9}")), None);
}

#[test]
fn a_url_filter_longer_than_1500_characters_is_refused() {
    assert_eq!(url_filter(&net(&"a".repeat(1500))).map(|s| s.len()), Some(1500));
    assert_eq!(url_filter(&net(&"a".repeat(1501))), None);
}

#[test]
fn a_rule_without_types_applies_to_everything_but_the_page_and_frames() {
    let mask = rule_mask(&net("x"));
    assert_eq!(mask & ResType::Document.bit(), 0);
    assert_eq!(mask & ResType::Subdocument.bit(), 0);
    let expected = ResType::Stylesheet.bit() | ResType::Script.bit() | ResType::Image.bit() | ResType::Font.bit() | ResType::Media.bit() | ResType::Xhr.bit() | ResType::Ping.bit() | ResType::Websocket.bit() | ResType::Other.bit();
    assert_eq!(mask, expected);
}

#[test]
fn a_rule_with_types_keeps_exactly_those_types() {
    let mut r = net("x");
    r.types = ResType::Image.bit();
    assert_eq!(rule_mask(&r), ResType::Image.bit());
}

#[test]
fn a_script_rule_lists_only_the_script_resource_type() {
    let l = export_text("||a.com^$script\n");
    let v = objects(&l);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0]["trigger"]["resource-type"], json!(["script"]));
    assert_eq!(v[0]["action"], json!({"type": "block"}));
    assert_eq!(v[0]["trigger"]["url-filter"], json!(r"^[^:]+://+([^:/]+\.)?a\.com[^a-z0-9_.%-]"));
}

#[test]
fn an_image_rule_covers_svg_documents_too() {
    let v = objects(&export_text("||a.com^$image\n"));
    assert_eq!(v[0]["trigger"]["resource-type"], json!(["image", "svg-document"]));
}

#[test]
fn an_xhr_rule_covers_raw_and_fetch_requests() {
    let v = objects(&export_text("||a.com^$xmlhttprequest\n"));
    assert_eq!(v[0]["trigger"]["resource-type"], json!(["raw", "fetch"]));
}

#[test]
fn a_document_rule_names_the_document_type_without_a_load_context() {
    let v = objects(&export_text("||a.com^$document\n"));
    assert_eq!(v.len(), 1);
    assert_eq!(v[0]["trigger"]["resource-type"], json!(["document"]));
    assert!(v[0]["trigger"].get("load-context").is_none());
}

#[test]
fn a_frame_rule_is_written_as_a_child_frame_load() {
    let v = objects(&export_text("||a.com^$subdocument\n"));
    assert_eq!(v.len(), 1);
    assert_eq!(v[0]["trigger"]["resource-type"], json!(["document"]));
    assert_eq!(v[0]["trigger"]["load-context"], json!(["child-frame"]));
}

#[test]
fn a_rule_naming_frames_and_scripts_is_written_twice() {
    let l = export_text("||a.com^$script,subdocument\n");
    let v = objects(&l);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0]["trigger"]["resource-type"], json!(["script"]));
    assert_eq!(v[1]["trigger"]["load-context"], json!(["child-frame"]));
}

#[test]
fn third_party_and_first_party_become_load_types() {
    let v = objects(&export_text("||a.com^$third-party\n||b.com^$first-party\n"));
    assert_eq!(v[0]["trigger"]["load-type"], json!(["third-party"]));
    assert_eq!(v[1]["trigger"]["load-type"], json!(["first-party"]));
}

#[test]
fn an_included_domain_becomes_if_domain_with_a_wildcard() {
    let v = objects(&export_text("||a.com^$domain=news.org\n"));
    assert_eq!(v[0]["trigger"]["if-domain"], json!(["*news.org"]));
    assert!(v[0]["trigger"].get("unless-domain").is_none());
}

#[test]
fn an_excluded_domain_becomes_unless_domain() {
    let v = objects(&export_text("||a.com^$domain=~news.org\n"));
    assert_eq!(v[0]["trigger"]["unless-domain"], json!(["*news.org"]));
    assert!(v[0]["trigger"].get("if-domain").is_none());
}

#[test]
fn a_rule_with_both_included_and_excluded_domains_cannot_be_written() {
    let l = export_text("||a.com^$domain=x.org|~y.org\n");
    assert_eq!(l.rules, 0);
    assert_eq!(l.unsupported, 1);
    assert_eq!(l.json, "[]");
}

#[test]
fn a_domain_with_a_quote_or_non_ascii_text_is_not_written() {
    let mut r = net("a");
    r.left_domain = true;
    r.domains = Some(DomainSet { include: vec!["b\"q.org".into()], exclude: vec![] });
    let mut out = String::new();
    assert!(!rule_json(&r, "{\"type\":\"block\"}", &mut out));
    assert!(out.is_empty(), "a refused rule leaves nothing behind");
    r.domains = Some(DomainSet { include: vec!["b\u{fc}cher.de".into()], exclude: vec![] });
    assert!(!rule_json(&r, "{\"type\":\"block\"}", &mut out));
    assert!(out.is_empty());
}

#[test]
fn a_pattern_with_non_ascii_text_is_counted_as_unsupported() {
    let l = export_text("||b\u{fc}cher.de^\n");
    assert_eq!((l.rules, l.unsupported), (0, 1));
}

#[test]
fn an_exception_is_written_as_ignore_previous_rules() {
    let v = objects(&export_text("@@||ok.com^\n"));
    assert_eq!(v.len(), 1);
    assert_eq!(v[0]["action"], json!({"type": "ignore-previous-rules"}));
}

#[test]
fn rules_are_written_in_the_order_webkit_needs() {
    let l = export_text("/banner.gif\n||a.com^\n@@||ok.com^\n||b.com^$important\n");
    let v = objects(&l);
    let kinds: Vec<&str> = v.iter().map(|o| o["action"]["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["block", "block", "ignore-previous-rules", "block"]);
    // domain rules come before path rules among the blocks
    assert_eq!(v[0]["trigger"]["url-filter"], json!(r"^[^:]+://+([^:/]+\.)?a\.com[^a-z0-9_.%-]"));
    assert_eq!(v[1]["trigger"]["url-filter"], json!(r"/banner\.gif"));
    assert_eq!(v[3]["trigger"]["url-filter"], json!(r"^[^:]+://+([^:/]+\.)?b\.com[^a-z0-9_.%-]"));
}

#[test]
fn the_block_limit_keeps_the_first_rules_and_counts_the_rest() {
    let l = export(&compile_lists(["||a.com^\n||b.com^\n||c.com^\n"]), 2, false);
    assert_eq!(objects(&l).len(), 2);
    assert_eq!((l.rules, l.over_limit), (2, 1));
}

#[test]
fn a_limit_of_zero_is_raised_to_one_rule() {
    let l = export(&compile_lists(["||a.com^\n||b.com^\n"]), 0, false);
    assert_eq!(objects(&l).len(), 1);
    assert_eq!(l.over_limit, 1);
}

#[test]
fn a_limit_above_webkits_maximum_is_lowered_to_it() {
    let l = export(&compile_lists(["||a.com^\n"]), usize::MAX, false);
    assert_eq!((l.rules, l.over_limit), (1, 0));
}

#[test]
fn exceptions_share_a_quarter_of_the_limit() {
    let l = export(&compile_lists(["@@||a.com^\n@@||b.com^\n"]), 4, false);
    assert_eq!(objects(&l).len(), 1);
    assert_eq!(l.over_limit, 1);
}

#[test]
fn important_rules_share_an_eighth_of_the_limit() {
    let l = export(&compile_lists(["||a.com^$important\n||b.com^$important\n"]), 8, false);
    assert_eq!(objects(&l).len(), 1);
    assert_eq!(l.over_limit, 1);
}

#[test]
fn generic_element_hiding_is_grouped_into_one_rule() {
    let l = export(&compile_lists(["##.ad\n##.promo\n"]), DEFAULT_LIMIT, true);
    assert_eq!(objects(&l), vec![json!({"trigger": {"url-filter": ".*"}, "action": {"type": "css-display-none", "selector": ".ad,.promo"}})]);
    assert_eq!(l.rules, 1);
}

#[test]
fn element_hiding_is_left_out_unless_asked_for() {
    let l = export(&compile_lists(["##.ad\n"]), DEFAULT_LIMIT, false);
    assert_eq!((l.json.as_str(), l.rules), ("[]", 0));
}

#[test]
fn site_specific_element_hiding_names_the_site() {
    let l = export(&compile_lists(["example.com##.banner\n"]), DEFAULT_LIMIT, true);
    assert_eq!(objects(&l), vec![json!({"trigger": {"url-filter": ".*", "if-domain": ["*example.com"]}, "action": {"type": "css-display-none", "selector": ".banner"}})]);
}

#[test]
fn site_specific_hiding_that_only_excludes_sites_is_not_written() {
    let l = export(&compile_lists(["~example.com##.banner\n"]), DEFAULT_LIMIT, true);
    assert_eq!(l.json, "[]");
}

#[test]
fn an_element_hiding_exception_is_never_written_as_hiding() {
    let l = export(&compile_lists(["#@#.ad\n"]), DEFAULT_LIMIT, true);
    assert_eq!(l.json, "[]");
}

#[test]
fn allowed_sites_get_a_last_rule_with_a_cleaned_name() {
    let b = compile_lists([""]);
    let hosts = vec!["Example.com".to_string(), "bad host".to_string(), String::new(), "ok-1.org".to_string()];
    let l = export_allowing(&b, DEFAULT_LIMIT, false, &hosts);
    let v = objects(&l);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0], json!({"trigger": {"url-filter": ".*", "if-domain": ["*example.com"]}, "action": {"type": "ignore-previous-rules"}}));
    assert_eq!(v[1]["trigger"]["if-domain"], json!(["*ok-1.org"]));
    assert_eq!(l.rules, 2);
}

#[test]
fn at_most_500_allowed_sites_are_written() {
    let hosts: Vec<String> = (0..600).map(|i| format!("h{i}.example")).collect();
    let l = export_allowing(&compile_lists([""]), DEFAULT_LIMIT, false, &hosts);
    assert_eq!(objects(&l).len(), 500);
}

#[test]
fn export_without_allowed_sites_is_the_same_as_export_with_an_empty_list() {
    let b = compile_lists(["||a.com^\n@@||b.com^\n"]);
    assert_eq!(export(&b, DEFAULT_LIMIT, false), export_allowing(&b, DEFAULT_LIMIT, false, &[]));
}

#[test]
fn an_empty_list_exports_an_empty_array() {
    let l = export_text("! just a comment\n");
    assert_eq!(l, JsonList { json: "[]".into(), rules: 0, unsupported: 0, over_limit: 0 });
}

#[test]
fn looks_valid_accepts_a_bracketed_array_only() {
    assert!(looks_valid("[]"));
    assert!(looks_valid("  [{\"a\":1}]\n"));
    assert!(!looks_valid("{}"));
    assert!(!looks_valid("["));
    assert!(!looks_valid(""));
}
