//! Test 70, lane w2-1 (2026-12-16): SDK chat rows over the REAL core of the shell (`AgentCore` with its real assistant, real settings, the real streaming HTTP client) and a model
//! server on a REAL loopback socket. The model on the other end is a stand-in that answers a fixed sentence. Not covered: a real model, a screen, the Compress chip drawn.
//! To remove: delete this file and its `mod` line.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use iyakki_ui_sdk::chatdesk::ChatDeskPort;

use super::AppCx;

fn real_cx(tag: &str) -> AppCx {
    use iyakki_core_api::PolicySource as _;
    let mut cx = super::tests::cx_with_admin_store(tag);
    let d = super::tests::temp_dir(&format!("{tag}-svc"));
    let up: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
    cx.services = super::tests::services_in(&d, up);
    cx.services.on_login("root", "rootpass12", true);
    let svc = iyakki_agent::services::Services::from_handle(&cx.services);
    let policies = Arc::new(iyakki_chatrun::apps::StorePolicies(cx.store.clone()));
    let p2 = policies.clone();
    cx.core = Arc::new(
        iyakki_agent::corehandle::AgentCore::new(svc.clone())
            .with_policies(policies)
            .with_embedded_assistant(svc.chat_backend(), Arc::new(move |u: &str| p2.policy_of(u)), Arc::new(iyakki_chatrun::apps::AuditLogSink(cx.audit.clone()))),
    );
    cx
}

/// An OpenAI-style model on the loopback: every request body is kept; the answer is the sentence.
fn loopback_model(answer: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let s3 = s2.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head_end, len) = loop {
                    let n = c.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        break (i + 4, head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0));
                    }
                };
                while buf.len() < head_end + len {
                    let n = c.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                s3.lock().unwrap().push(String::from_utf8_lossy(&buf[head_end..]).to_string());
                let out = serde_json::json!({"choices": [{"message": {"content": answer}}], "usage": {"prompt_tokens": 11, "completion_tokens": 4}}).to_string();
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
                let _ = c.flush();
            });
        }
    });
    (format!("http://127.0.0.1:{port}/v1"), seen)
}

// ---- F-SDK-8901: the Compress switch of the real desk, over the real assistant of the core and a real socket

#[test]
fn the_real_desk_shortens_the_pending_group_through_the_real_core_assistant_and_a_real_socket_and_closes_its_session() {
    let cx = real_cx("w21-compress");
    let (url, seen) = loopback_model("Make it short.");
    {
        use iyakki_shared::providers::{Kind, ProviderCfg};
        let svc = iyakki_agent::services::Services::from_handle(&cx.services);
        let mut st = svc.settings.lock().unwrap();
        let mut p = ProviderCfg::new("local", Kind::Compat);
        p.base_url = Some(url);
        p.models = vec!["m".into()];
        st.upsert_provider(p).unwrap();
        st.set_chat(Some(iyakki_shared::settings::ModelChoice { provider: "local".into(), model: "m".into() })).unwrap();
    }
    let mut p = super::chat_sdk::CoreChatDeskPort::new(&cx);
    let out = p.compress("please could you make this really very long text a lot shorter");
    assert_eq!(out, Ok("Make it short.".to_string()), "the answer of the model at the other end of the socket is the shortened text");
    let bodies = seen.lock().unwrap().clone();
    assert_eq!(bodies.len(), 1, "one request to the model: {bodies:?}");
    assert!(bodies[0].contains("Shorten the text between the markers") && bodies[0].contains("really very long text"), "the text left through the core's assistant: {}", bodies[0]);
    let body: serde_json::Value = serde_json::from_str(&bodies[0]).unwrap();
    assert!(body.get("tools").is_none_or(|t| t.as_array().is_some_and(|a| a.is_empty())), "a shortening offers the model no tool: {}", bodies[0]);
    // the conversation of its own is closed: asking again opens another one and works the same
    assert_eq!(p.compress("second text to shorten"), Ok("Make it short.".to_string()));
    assert_eq!(seen.lock().unwrap().len(), 2);
    // KI-50303: the same shortening as work for another thread (what the app's heartbeat starts as a job): the port is not needed there
    let work = p.compress_job("third text to shorten").expect("the real desk offers the shortening for a worker");
    let out = crate::tab::spawn(move || work(&|| false)).join().unwrap();
    assert_eq!(out, Ok("Make it short.".to_string()));
    assert_eq!(seen.lock().unwrap().len(), 3);
    // a shortening that is cancelled ends with the word the app shows
    let work = p.compress_job("fourth").unwrap();
    let out = crate::tab::spawn(move || work(&|| true)).join().unwrap();
    assert!(out == Err("stopped".to_string()) || out == Ok("Make it short.".to_string()), "stopped, unless the model had already answered: {out:?}");
}
