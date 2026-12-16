//! Test 70 lane 2 (2026-12-15): SDK apps over the REAL stores of the core, as in `real_batch3_tests`: the INBOX app's secret and browser questions over the real
//! secret-request book, the real user vault and the real consent book; the FLOWS app's tools over the real flows engine of a signed-in account. The stand-ins are
//! only the outside network (`Offline`). Not covered: a model choosing the tools, a card drawn on a screen, a real browser question from a real engine.
//! To remove: delete this file and its `mod` line.

use std::sync::Arc;

use super::conformance_real::cx;
use super::AppCx;
use iyakki_agent::services::Services;
use iyakki_ui_sdk::inbox::{Answer, InboxPort};

fn real_cx(tag: &str) -> AppCx {
    let mut cx = cx(tag);
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(Services::from_handle(&cx.services)));
    cx
}

// ---- F-SDK-1003: INBOX, the secret requests and the browser questions over the real book, vault and consent store

#[test]
fn a_secret_request_is_typed_into_the_real_vault_and_the_value_is_in_no_audit_line_and_no_plain_file() {
    let cx = real_cx("t70-inbox-secret");
    let user = cx.session.user.clone();
    let svc = Services::from_handle(&cx.services);
    let id = svc.secret_requests.create(&user, "wifi", "the home Wi-Fi", "password", 1).unwrap();
    let other = svc.secret_requests.create("somebody-else", "mqtt", "for the broker", "password", 1).unwrap();
    let mut port = super::inbox_sdk::CoreInboxPort::new(&cx);
    let waiting = port.secret_requests();
    assert_eq!(waiting.len(), 1, "only the person's own request: {waiting:?}");
    assert_eq!(waiting[0].id, id);
    assert!(waiting[0].purpose.contains("home Wi-Fi"));
    // a request that is not the person's cannot be answered here
    assert!(port.answer_secret(&other, "svc.mqtt", "Zx9-not-this").is_err());
    // an empty value and a bad name are refused in words and the request still waits
    assert!(port.answer_secret(&id, "svc.wifi", "").unwrap_err().contains("type the secret"));
    assert!(port.answer_secret(&id, "Bad Name", "x").is_err());
    assert_eq!(port.secret_requests().len(), 1);
    // the typed value goes to the vault only; the waiting tool is told the name
    let value = "Qv7-typed-secret-4411";
    assert_eq!(port.answer_secret(&id, "svc.wifi", value).unwrap(), "svc.wifi");
    assert_eq!(svc.user_get(&user, "svc.wifi").unwrap().as_str(), value, "the real user vault holds it");
    assert_eq!(svc.secret_requests.wait(&id, std::time::Duration::from_millis(10)), Some(iyakki_shared::secretreq::Outcome::Stored("svc.wifi".into())));
    assert!(port.secret_requests().is_empty());
    assert!(port.answer_secret(&id, "svc.wifi", value).is_err(), "answered once");
    // nowhere else: not in the audit log, not in any file under the data folder in plain text
    let audit = cx.audit.recent(400).join("\n");
    assert!(!audit.contains(value), "{audit}");
    fn holds(dir: &std::path::Path, needle: &str) -> bool {
        std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
            let p = e.path();
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.is_dir() => holds(&p, needle),
                Ok(m) if m.is_file() => std::fs::read(&p).map(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes())).unwrap_or(false),
                _ => false,
            }
        })
    }
    assert!(!holds(svc.dir(), value), "the vault file is encrypted: the value is in no file in plain text");
}

#[test]
fn a_cancelled_secret_request_tells_the_waiting_tool_no_and_stores_nothing_in_the_real_vault() {
    let cx = real_cx("t70-inbox-cancel");
    let user = cx.session.user.clone();
    let svc = Services::from_handle(&cx.services);
    let id = svc.secret_requests.create(&user, "token", "for the build", "token", 1).unwrap();
    let mut port = super::inbox_sdk::CoreInboxPort::new(&cx);
    port.cancel_secret(&id).unwrap();
    assert_eq!(svc.secret_requests.wait(&id, std::time::Duration::from_millis(10)), Some(iyakki_shared::secretreq::Outcome::Cancelled));
    assert!(svc.user_get(&user, "svc.token").is_err(), "nothing was stored");
    assert!(port.secret_requests().is_empty());
    assert!(port.cancel_secret(&id).is_err(), "once");
}

#[test]
fn the_inbox_app_lists_the_real_secret_requests_and_browser_questions_with_the_approvals_and_the_tool_shows_the_form() {
    use iyakki_shared::browserconsent::{willingness_text, ConsentKind};
    let cx = real_cx("t70-inbox-app");
    let user = cx.session.user.clone();
    let svc = Services::from_handle(&cx.services);
    svc.secret_requests.create(&user, "wifi", "the home Wi-Fi", "password", 1).unwrap();
    let q = svc.browser.consent.create(&user, ConsentKind::Look, "a.test", &willingness_text("a.test", None), "open the page", 1).unwrap();
    let mut app = iyakki_app_inbox::InboxApp::new(Box::new(super::inbox_sdk::CoreInboxPort::new(&cx)));
    let list = app.run_tool("inbox_questions_list", "{}").unwrap();
    assert!(list.contains("wifi") && list.contains("a.test"), "{list}");
    assert!(!list.contains("open the page") || list.contains("a.test"), "{list}");
    // the real consent book answers: the question is not waiting afterwards
    let mut port = super::inbox_sdk::CoreInboxPort::new(&cx);
    assert_eq!(port.browser_questions().len(), 1);
    port.answer_browser(&q, Answer::Allow).unwrap();
    assert!(port.browser_questions().is_empty());
}

// ---- F-SDK-3002: the FLOWS app's tools over the real flows engine

fn make_flow(svc: &Arc<Services>, cx: &AppCx, id: &str, name: &str) {
    let env = iyakki_agent::flows::FlowEnv::open(svc, &cx.session.user, &cx.session.policy).unwrap();
    let mut f = iyakki_flow::model::Flow::new(id, name);
    f.nodes.push(iyakki_flow::model::Node::new("start", "start", serde_json::json!({})));
    f.nodes.push(iyakki_flow::model::Node::new("end", "end", serde_json::json!({})));
    f.edges.push(iyakki_flow::model::Edge::new("start", "end"));
    env.create_draft(f, &env.who()).unwrap();
}

#[test]
fn the_flows_tools_read_make_change_and_delete_flows_in_the_real_engine_of_the_account() {
    let cx = real_cx("t70-flows-tools");
    let svc = Services::from_handle(&cx.services);
    make_flow(&svc, &cx, "f1", "Daily");
    let port = super::flows_sdk::core_flows_port(&cx).expect("the real core serves the flows jobs");
    let mut app = iyakki_app_flows::FlowsApp::new(Box::new(port));
    // free reads over what the engine holds
    assert!(app.run_tool("flows_history", r#"{"flow":"f1"}"#).unwrap().contains("no published version"));
    let view = app.run_tool("flows_draft_view", r#"{"flow":"f1"}"#).unwrap();
    assert!(view.contains("start") && view.contains("end"), "{view}");
    let export = app.run_tool("flows_export", r#"{"flow":"f1"}"#).unwrap();
    assert!(export.contains("Daily") && !export.is_empty(), "{export}");
    assert!(!app.run_tool("flows_templates", "{}").unwrap().is_empty());
    assert!(app.run_tool("flows_hooks", "{}").is_ok());
    assert!(app.run_tool("flows_history", r#"{"flow":"nope"}"#).is_err(), "a flow that is not there is refused in words");
    // changes: a new flow, an import of the export, the draft's arrow taken away and put back
    let made = app.run_tool("flows_new", r#"{"name":"Weekly"}"#).unwrap();
    assert!(made.starts_with("Made ") && made.contains("It is a draft"), "{made}");
    let imported = app.run_tool("flows_import", &serde_json::json!({ "text": export }).to_string()).unwrap();
    assert!(imported.starts_with("Imported as "), "{imported}");
    let env = iyakki_agent::flows::FlowEnv::open(&svc, &cx.session.user, &cx.session.policy).unwrap();
    let draft_edges = |id: &str| env.export_json(id).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["edges"].as_array().map(Vec::len)).unwrap_or(usize::MAX);
    assert_eq!(draft_edges("f1"), 1);
    app.run_tool("flows_draft_unlink", r#"{"flow":"f1","from":"start","to":"end"}"#).unwrap();
    assert_eq!(draft_edges("f1"), 0, "the engine's draft lost the arrow");
    app.run_tool("flows_draft_connect", r#"{"flow":"f1","from":"start","to":"end"}"#).unwrap();
    assert_eq!(draft_edges("f1"), 1, "and has it again");
    // delete: gone from the engine, once
    assert!(app.run_tool("flows_delete", r#"{"flow":"f1"}"#).is_ok());
    assert!(!env.summaries().iter().any(|f| f.id == "f1") && env.export_json("f1").is_err(), "the engine no longer holds the flow");
    assert!(env.summaries().len() >= 2, "the new flow and the import are still there");
    assert!(app.run_tool("flows_delete", r#"{"flow":"f1"}"#).is_err(), "once");
}

// ---- F-SDK-7600, F-SDK-1242: DASH over the real engine, the real vault and the real dashboard files of the account

#[test]
fn dash_keeps_a_new_secret_in_the_real_vault_under_a_made_name_and_shares_a_board_through_the_real_engine() {
    use iyakki_ui_sdk::dash::{DashPort, ShareRow};
    let cx = real_cx("t70-dash");
    let user = cx.session.user.clone();
    let svc = Services::from_handle(&cx.services);
    let mut port = super::dash_sdk::CoreDashPort::new(&cx);
    // the secret typed in the masked field: the reference comes back, the real user vault holds the value
    let secret = "Pw9-dash-typed-8812";
    let entry = port.new_secret("Prometheus password", secret).unwrap();
    let name = entry.strip_prefix("uvault:").expect("a reference to the person's own vault");
    assert!(name.starts_with("svc.dash-prometheus-password-"), "{entry}");
    assert_eq!(svc.user_get(&user, name).unwrap().as_str(), secret);
    assert!(!cx.audit.recent(400).join("\n").contains(secret), "the audit names the entry, never the value");
    // a board the person owns is shared with another account through the engine (the real files hold the grant)
    let id = port.create("Shared board", None).unwrap();
    assert!(port.boards().unwrap().iter().any(|b| b.id == id));
    assert!(port.shares(&id).unwrap().is_empty(), "nobody yet");
    let with = vec![ShareRow { name: "somebody-else".into(), operator: false }];
    match port.set_shares(&id, &with) {
        Err(iyakki_ui_sdk::dash::DashError::Refused(e)) => assert!(e.contains("there is no account"), "{e}"),
        other => panic!("an account that does not exist must be refused in words: {other:?}"),
    }
    assert!(port.shares(&id).unwrap().is_empty(), "a refused share changes nothing");
    cx.store.lock().unwrap().create_user(&cx.session, "annie", "anniepass-123", iyakki_sec::policy::Role::User).unwrap();
    port.set_shares(&id, &[ShareRow { name: "annie".into(), operator: true }]).unwrap();
    let now = port.shares(&id).unwrap();
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!((now[0].name.as_str(), now[0].operator), ("annie", true));
    port.set_shares(&id, &[]).unwrap();
    assert!(port.shares(&id).unwrap().is_empty(), "taking the share away works");
    // F-SDK-8402 and F-SDK-9300 over the real context: with no zone kept, the board's axis is in the machine's own zone (the real system zone of this computer),
    // and a zone kept for the account is a real file that a new port over the same account reads
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let own = iyakki_clock::Zone::system().local(now).offset / 60;
    assert_eq!(port.zone_offset_min(), own, "no zone kept: the machine's own zone");
    assert_eq!(port.zone_name(), None);
    port.set_zone_name("Asia/Kolkata").unwrap();
    assert_eq!(port.zone_offset_min(), 330);
    assert_eq!(super::dash_sdk::CoreDashPort::new(&cx).zone_name().as_deref(), Some("Asia/Kolkata"), "a new port over the same account reads the kept zone");
    // a board that was shared with the person cannot be shared on
    assert!(port.shares("share:other:board").is_err());
    port.delete(&id).unwrap();
    assert!(!port.boards().unwrap().iter().any(|b| b.id == id));
}
