use super::*;
use crate::agent::Risk;
use serde_json::json;

const LEMONADE: &str = "request (64448 tokens) exceeds the available context size (52736 tokens)";

fn def(name: &str, words: usize) -> ToolDef {
    ToolDef { spec: ToolSpec { name: name.into(), description: "word ".repeat(words), schema: json!({"type": "object"}) }, risk: Risk::Safe, untrusted: false }
}

#[test]
fn the_real_lemonade_error_gives_the_request_and_the_context() {
    assert_eq!(parse_context_error(LEMONADE), Some(ContextError { request: Some(64448), limit: Some(52736) }));
    // wrapped by the provider layer, with an HTTP status and a JSON body around it
    let wrapped = format!("Lemonade answered 400 Bad Request: {{\"error\":{{\"message\":\"{LEMONADE}\",\"type\":\"exceed_context_size_error\",\"n_prompt_tokens\":64448,\"n_ctx\":52736}}}}");
    assert_eq!(parse_context_error(&wrapped), Some(ContextError { request: Some(64448), limit: Some(52736) }));
    // the second figure seen on the device
    assert_eq!(parse_context_error("request (64900 tokens) exceeds the available context size (52736 tokens), try increasing it"), Some(ContextError { request: Some(64900), limit: Some(52736) }));
}

#[test]
fn other_providers_wordings_are_read_and_unrelated_errors_are_not() {
    assert_eq!(parse_context_error("This model's maximum context length is 8192 tokens. However, you requested 9000 tokens (8000 in the messages)"), Some(ContextError { request: Some(9000), limit: Some(8192) }));
    assert_eq!(parse_context_error("prompt is too long: 210000 tokens > 200000 maximum"), Some(ContextError { request: Some(210000), limit: Some(200000) }));
    assert_eq!(parse_context_error("{\"n_prompt_tokens\":7000,\"n_ctx\":4096}"), Some(ContextError { request: Some(7000), limit: Some(4096) }));
    // the server says it without numbers: still a context error, nothing to learn
    assert_eq!(parse_context_error("context_length_exceeded"), Some(ContextError { request: None, limit: None }));
    for other in ["401 unauthorized: bad key", "connection refused", "this model does not support tools", "rate limit exceeded, retry in 20 s", ""] {
        assert_eq!(parse_context_error(other), None, "{other}");
    }
}

#[test]
fn the_limit_is_remembered_per_model_and_an_unnamed_model_is_not_remembered() {
    assert_eq!(known_limit("ctxfit-test-a"), None);
    remember_limit("ctxfit-test-a", 52736);
    assert_eq!(known_limit("ctxfit-test-a"), Some(52736));
    assert_eq!(known_limit("ctxfit-test-b"), None);
    remember_limit("", 100);
    assert_eq!(known_limit(""), None);
}

#[test]
fn the_smallest_group_that_covers_the_need_goes_first_and_always_offered_groups_never_go() {
    let defs = vec![def("web_search", 4000), def("pdf_output_set", 3000), def("keyboard_set", 400), def("radio_play", 800), def("vault_request", 1000), def("ask_user", 1000)];
    let mut loaded: BTreeSet<Group> = Group::ALL.into_iter().collect();
    let none = BTreeSet::new();
    let cut = crate::tokenbudget::spec_tokens(&defs[2].spec) + 10;
    let dropped = drop_groups(&defs, &mut loaded, &none, cut);
    assert!(!dropped.is_empty() && dropped.iter().all(|g| !g.always()), "{dropped:?}");
    assert!(loaded.contains(&Group::Web) && loaded.contains(&Group::Vault) && loaded.contains(&Group::Files) && loaded.contains(&Group::Extra));
    // a huge need drops every optional group and stops
    let mut all: BTreeSet<Group> = Group::ALL.into_iter().collect();
    let dropped = drop_groups(&defs, &mut all, &none, 10_000_000);
    assert!(dropped.contains(&Group::Settings) && dropped.contains(&Group::Radio));
    assert!(all.iter().all(|g| g.always() || !dropped.contains(g)));
    assert!(droppable(&defs, &all, &none).is_empty());
    // a group the model asked for by name is kept
    let mut some: BTreeSet<Group> = Group::ALL.into_iter().collect();
    let keep: BTreeSet<Group> = [Group::Settings].into_iter().collect();
    let dropped = drop_groups(&defs, &mut some, &keep, 10_000_000);
    assert!(!dropped.contains(&Group::Settings) && some.contains(&Group::Settings));
}

#[test]
fn the_notice_names_the_groups_in_one_line() {
    let n = notice(&[Group::Settings, Group::Radio]);
    assert_eq!(n, "Some tool groups were left out so the request fits the model's context: settings, radio; ask for them one at a time");
    assert!(!n.contains('\n'));
}

#[test]
fn the_system_text_loses_its_trailing_lines_but_never_the_base_prompt() {
    let base = crate::toolblock::COMPACT_PROMPT;
    let sys = format!("{base}\nWORKSPACE state line\n{}", (0..40).map(|i| format!("RULE{i} {}", "x".repeat(400))).collect::<Vec<_>>().join("\n"));
    let t = trim_system(&sys, (base.len() as u64 / 4) + 600);
    assert!(t.starts_with(base) && t.contains("WORKSPACE state line"), "base and state stay");
    assert!(t.len() < sys.len() / 2 && !t.contains("RULE39") && t.contains("RULE0"), "{}", t.len());
    assert!(t.len() as u64 <= base.len() as u64 + 2400 + 8);
    // a budget below the base prompt keeps the base prompt whole
    assert_eq!(trim_system(&sys, 10), base);
    // a text that fits is not touched
    assert_eq!(trim_system("short", 1000), "short");
}

#[test]
fn core_groups_go_last_and_only_the_web_and_the_vault() {
    let defs = vec![def("web_search", 400), def("vault_request", 400), def("read_file", 400), def("ask_user", 50)];
    let mut loaded: BTreeSet<Group> = Group::ALL.into_iter().filter(|g| g.always()).collect();
    let out = drop_core_groups(&defs, &mut loaded, 100_000);
    assert_eq!(out, vec![Group::Web, Group::Vault]);
    assert!(loaded.contains(&Group::Files) && loaded.contains(&Group::Extra));
}
