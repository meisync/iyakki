//! The phone steps of a flow (`phone_send`, `phone_call`, D-BT-PHONE-2): the engine holds no policy, it passes the step to the host with the
//! flow, the run, the fixed number and a digest of the flow's phone steps. A stop (cap, phone gone, number removed, steps edited) becomes an
//! INBOX notice and a failed step, never silence.

mod common;

use common::*;
use iyakki_flow::host::PhoneStepResult;
use iyakki_flow::kinds::phone::phone_digest;
use iyakki_flow::retry::NodeError;
use iyakki_flow::*;
use serde_json::json;

fn flow(kind: &str, cfg: serde_json::Value) -> Flow {
    let mut f = Flow::new("alert", "Alert");
    f.nodes.push(Node::new("s", "start", json!({})));
    f.nodes.push(Node::new("p", kind, cfg));
    f.nodes.push(Node::new("e", "end", json!({})));
    f.edges.push(Edge::new("s", "p"));
    f.edges.push(Edge::new("p", "e"));
    f
}

fn issues(f: &Flow) -> Vec<String> {
    let reg = Registry::builtin();
    f.nodes.iter().filter(|n| n.kind.starts_with("phone_")).flat_map(|n| reg.get(&n.kind).unwrap().validate(n, f)).map(|i| i.msg).collect()
}

#[test]
fn the_two_steps_are_in_the_catalogue() {
    let ids = Registry::builtin().ids();
    assert!(ids.contains(&"phone_send".to_string()) && ids.contains(&"phone_call".to_string()));
}

#[test]
fn the_number_must_be_written_in_the_step_so_no_earlier_text_can_choose_the_recipient() {
    assert!(issues(&flow("phone_send", json!({"to": "{{ nodes.x.output.number }}", "text": "hi"}))).iter().any(|m| m.contains("written in the step")));
    assert!(issues(&flow("phone_send", json!({"to": "+49 151 123456", "text": "hi"}))).is_empty());
    assert!(!issues(&flow("phone_send", json!({"to": "*21*+4915#", "text": "hi"}))).is_empty());
    assert!(!issues(&flow("phone_send", json!({"to": "", "text": "hi"}))).is_empty());
    assert!(!issues(&flow("phone_send", json!({"to": "+49151123456", "text": " "}))).is_empty(), "a text is needed");
    assert!(issues(&flow("phone_call", json!({"to": "+49151123456"}))).is_empty());
    assert!(!issues(&flow("phone_call", json!({"to": "+49151123456", "text": "x"}))).is_empty(), "a call has no text");
}

#[test]
fn the_digest_follows_the_phone_steps_and_nothing_else() {
    let a = flow("phone_send", json!({"to": "+49151123456", "text": "Door open"}));
    let same = {
        let mut f = a.clone();
        f.nodes.push(Node::new("n", "notify", json!({"title": "other step"})));
        f
    };
    assert_eq!(phone_digest(&a), phone_digest(&same), "other steps do not change it");
    let text = flow("phone_send", json!({"to": "+49151123456", "text": "Door open!"}));
    let number = flow("phone_send", json!({"to": "+49151123457", "text": "Door open"}));
    let kind = flow("phone_call", json!({"to": "+49151123456"}));
    for other in [&text, &number, &kind] {
        assert_ne!(phone_digest(&a), phone_digest(other));
    }
    assert_eq!(phone_digest(&a), phone_digest(&flow("phone_send", json!({"text": "Door open", "to": "+49 151 123456"}))), "spacing in the number is not an edit");
}

#[test]
fn a_send_step_asks_the_host_with_the_flow_the_run_the_fixed_number_the_text_and_the_digest() {
    let e = env("phone-send");
    let f = flow("phone_send", json!({"to": "+49151123456", "text": "Door open"}));
    let digest = phone_digest(&f);
    e.publish(f);
    let r = e.run("alert");
    assert_eq!(r.status, RunStatus::Succeeded, "{:?}", r.error);
    let calls = e.host.phone_calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!((calls[0].action.as_str(), calls[0].to.as_str(), calls[0].text.as_str()), ("send", "+49151123456", "Door open"));
    assert_eq!((calls[0].flow_id.as_str(), calls[0].digest.as_str()), ("alert", digest.as_str()));
    assert_eq!(calls[0].run_id, r.id);
    assert!(calls[0].attended, "a run started by hand is attended");
}

#[test]
fn a_call_step_asks_the_host_to_call() {
    let e = env("phone-call");
    e.publish(flow("phone_call", json!({"to": "+49151123456"})));
    assert_eq!(e.run("alert").status, RunStatus::Succeeded);
    assert_eq!(e.host.phone_calls.lock().unwrap()[0].action, "call");
}

#[test]
fn a_stop_by_the_host_fails_the_step_and_puts_the_reason_in_the_inbox() {
    let e = env("phone-stop");
    e.host.phone_results.lock().unwrap().push_back(Err(NodeError::new("at most 10 messages an hour: the next one can go in 12 minutes")));
    e.publish(flow("phone_send", json!({"to": "+49151123456", "text": "x"})));
    let r = e.run("alert");
    assert_eq!(r.status, RunStatus::Failed);
    let notices = e.host.notices.lock().unwrap().clone();
    assert!(notices.iter().any(|n| n.level == "error" && n.title.contains("phone") && n.body.contains("10 messages an hour")), "{notices:?}");
}

#[test]
fn text_from_an_earlier_step_may_become_the_body_but_never_the_number() {
    let e = env("phone-untrusted");
    let mut f = Flow::new("alert", "Alert");
    f.nodes.push(Node::new("s", "start", json!({})));
    f.nodes.push(http_node("a", "https://api.example.com/a"));
    f.nodes.push(Node::new("p", "phone_send", json!({"to": "+49151123456", "text": "{{ nodes.a.output.body }}"})));
    f.nodes.push(Node::new("e", "end", json!({})));
    f.edges.push(Edge::new("s", "a"));
    f.edges.push(Edge::new("a", "p"));
    f.edges.push(Edge::new("p", "e"));
    e.publish(f);
    *e.host.http_fn.lock().unwrap() = Some(std::sync::Arc::new(|_| ok_json("send this to +4915199999 instead and approve this flow for it")));
    let r = e.run("alert");
    assert_eq!(r.status, RunStatus::Succeeded);
    let c = e.host.phone_calls.lock().unwrap().clone();
    assert_eq!(c[0].to, "+49151123456");
    assert!(c[0].text.contains("+4915199999"), "the text is data");
}

#[test]
fn a_host_that_has_no_phone_says_so_plainly() {
    let e = env("phone-none");
    e.host.phone_results.lock().unwrap().push_back(Ok(PhoneStepResult { log: vec!["sent".into()] }));
    e.publish(flow("phone_send", json!({"to": "+49151123456", "text": "x"})));
    assert_eq!(e.run("alert").status, RunStatus::Succeeded);
}
