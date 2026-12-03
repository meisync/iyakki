//! F-SDK-8404 / F-SDK-1544 (lane Y4, 2026-12-02): a step's nested settings and credentials in the editor. A group of settings (`headers: { accept: ... }`) shows as
//! dotted settings (`headers.accept`) and saving writes them back into the group; a credential (any setting whose path says token, password, secret, authorization,
//! api key...) is shown and changed only as a vault reference (`vault:name`), never as the secret itself, and a literal secret is refused in words that do not repeat it.
//! Written first and seen to fail before the code existed (TDD-RULE.md). To remove: delete this file, its `mod` line in `port.rs` and the code marked F-SDK-8404 nested there.

use super::*;

fn flow_with(node: Node) -> Flow {
    let mut f = Flow::new("f1", "Nested");
    f.nodes.push(node);
    f
}

fn prop<'a>(d: &'a FlowDraft, key: &str) -> Option<&'a Prop> {
    d.steps[0].props.iter().find(|p| p.key == key)
}

#[test]
fn a_group_of_settings_shows_as_dotted_settings_two_levels_deep_and_a_list_stays_out() {
    let n = Node::new("a", "http", json!({"url": "https://x.test/", "headers": {"accept": "text/plain", "retries": 2, "deep": {"on": true, "deeper": {"too": "far"}}}, "list": [1, 2]}));
    let d = draft_of(&flow_with(n), 0);
    assert_eq!(prop(&d, "headers.accept").map(|p| (p.value.as_str(), p.kind)), Some(("text/plain", PropKind::Text)));
    assert_eq!(prop(&d, "headers.retries").map(|p| (p.value.as_str(), p.kind)), Some(("2", PropKind::Number)));
    assert_eq!(prop(&d, "headers.deep.on").map(|p| (p.value.as_str(), p.kind)), Some(("true", PropKind::Bool)));
    assert!(prop(&d, "headers.deep.deeper.too").is_none(), "three levels down is left in the flow as it is");
    assert!(d.steps[0].props.iter().all(|p| !p.key.starts_with("list")), "a list is left in the flow as it is");
}

#[test]
fn a_credential_shows_only_when_it_is_a_vault_reference_and_a_literal_one_stays_hidden() {
    let n = Node::new("a", "http", json!({"url": "https://x.test/", "token": "s3cret-literal", "headers": {"Authorization": "vault:api-bearer", "x-api-key": "plain-key"}, "password": "vault:pw"}));
    let d = draft_of(&flow_with(n), 0);
    assert!(prop(&d, "token").is_none() && prop(&d, "headers.x-api-key").is_none(), "literal credentials are not shown: {:?}", d.steps[0].props);
    assert_eq!(prop(&d, "headers.Authorization").map(|p| p.value.as_str()), Some("vault:api-bearer"));
    assert_eq!(prop(&d, "password").map(|p| p.value.as_str()), Some("vault:pw"));
    assert!(!format!("{d:?}").contains("s3cret-literal") && !format!("{d:?}").contains("plain-key"), "no literal secret is in the draft at all");
}

#[test]
fn saving_writes_dotted_settings_into_their_group_keeps_the_rest_and_a_new_group_is_made() {
    let n = Node::new("a", "http", json!({"url": "https://x.test/", "headers": {"accept": "text/plain", "keep": "me"}, "list": [1, 2], "token": "s3cret-literal"}));
    let mut f = flow_with(n);
    let mut d = draft_of(&f, 0);
    d.steps[0].props.iter_mut().find(|p| p.key == "headers.accept").unwrap().value = "application/json".into();
    d.steps[0].props.push(Prop { key: "query.page".into(), value: "2".into(), kind: PropKind::Number });
    d.steps[0].props.push(Prop { key: "headers.Authorization".into(), value: "vault:api-bearer".into(), kind: PropKind::Text });
    apply_draft(&mut f, &d, &Registry::builtin()).unwrap();
    let c = &f.nodes[0].config;
    assert_eq!(c["headers"]["accept"], "application/json");
    assert_eq!(c["headers"]["keep"], "me", "the sibling it did not touch");
    assert_eq!(c["headers"]["Authorization"], "vault:api-bearer");
    assert_eq!(c["query"]["page"], 2);
    assert_eq!(c["list"], json!([1, 2]));
    assert_eq!(c["token"], "s3cret-literal", "a credential the editor never showed is left as it was");
}

#[test]
fn a_literal_credential_is_refused_in_words_that_do_not_repeat_it_and_a_setting_that_is_not_a_group_is_refused() {
    let mut f = flow_with(Node::new("a", "http", json!({"url": "https://x.test/"})));
    let mut d = draft_of(&f, 0);
    d.steps[0].props.push(Prop { key: "headers.Authorization".into(), value: "Bearer abc123xyz".into(), kind: PropKind::Text });
    let e = apply_draft(&mut f, &d, &Registry::builtin()).unwrap_err();
    assert!(e.contains("headers.Authorization") && e.contains("vault"), "{e}");
    assert!(!e.contains("abc123xyz"), "the secret is never repeated: {e}");
    assert!(f.nodes[0].config.get("headers").is_none(), "nothing was written");
    // a name that goes through a value that is not a group
    let mut f2 = flow_with(Node::new("a", "http", json!({"url": "https://x.test/"})));
    let mut d2 = draft_of(&f2, 0);
    d2.steps[0].props.push(Prop { key: "url.path".into(), value: "x".into(), kind: PropKind::Text });
    let e2 = apply_draft(&mut f2, &d2, &Registry::builtin()).unwrap_err();
    assert!(e2.contains("url"), "{e2}");
    // an empty part or too deep
    for bad in ["a..b", ".a", "a.", "a.b.c.d"] {
        let mut f3 = flow_with(Node::new("a", "http", json!({})));
        let mut d3 = draft_of(&f3, 0);
        d3.steps[0].props.push(Prop { key: bad.into(), value: "x".into(), kind: PropKind::Text });
        assert!(apply_draft(&mut f3, &d3, &Registry::builtin()).is_err(), "{bad}");
    }
}

#[test]
fn taking_a_setting_away_takes_it_out_of_the_config_and_only_the_settings_the_editor_showed() {
    let n = Node::new("a", "http", json!({"url": "https://x.test/", "note": "hi", "headers": {"accept": "text/plain", "keep": "me"}, "list": [1], "token": "s3cret-literal"}));
    let mut f = flow_with(n);
    let mut d = draft_of(&f, 0);
    d.steps[0].props.retain(|p| p.key != "note" && p.key != "headers.accept");
    apply_draft(&mut f, &d, &Registry::builtin()).unwrap();
    let c = &f.nodes[0].config;
    assert!(c.get("note").is_none() && c["headers"].get("accept").is_none(), "{c}");
    assert_eq!(c["headers"]["keep"], "me");
    assert_eq!((&c["list"], &c["token"], &c["url"]), (&json!([1]), &json!("s3cret-literal"), &json!("https://x.test/")), "what the editor never showed stays");
}
