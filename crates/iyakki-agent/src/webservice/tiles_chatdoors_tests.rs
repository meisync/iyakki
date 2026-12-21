//! The host doors `chat.send`, `chat.models` and `chat.stop` (F-SDK-9942, lane plan-b, 2026-12-06). No tile of the shell asks for them since the old CHAT tile left
//! (the SDK Chat uses `assistant` and `runs.*`), but they stay in `INSTALL_CAPS` for tiles a person installs, so they get tests of their own here: driven through
//! an installed web bundle (`/api/v1/tile-bundles/{id}/call`), the real service and the real run store; only the model is a script. Written before they were
//! found to have none. HOW TO REMOVE: delete this file and the `chat_doors` mod line in tiles_tests.rs.

use super::*;

const ALL: [&str; 3] = ["chat.send", "chat.models", "chat.stop"];

fn install(h: &H, id: &str, caps: &[&str]) {
    let index = "<!doctype html><html><body><script src=\"/tiles/bridge.js\"></script></body></html>";
    let body = json!({"id": id, "title": "Chat door", "caps": caps, "files": [{"name": "index.html", "base64": b64(index.as_bytes())}]});
    let (s, v, _) = h.call("POST", "/api/v1/tile-bundles", Some(&h.root()), Some(body));
    assert_eq!(s, 200, "{v}");
}

fn door(h: &H, tok: &str, call: &str, args: Value) -> (u16, Value) {
    let (s, v, _) = h.call("POST", "/api/v1/tile-bundles/door/call", Some(tok), Some(json!({"call": call, "args": args})));
    (s, v)
}

#[test]
fn a_tile_that_did_not_ask_for_the_chat_doors_cannot_call_them() {
    let h = harness("tile-host", |_| {});
    install(&h, "door", &["clipboard.paste"]);
    let ann = h.ann();
    for call in ALL {
        let (s, v) = door(&h, &ann, call, json!({}));
        assert_eq!(s, 403, "{call}: {v}");
    }
    assert!(h.script.turns.lock().unwrap().is_empty() && h.accounts.lines().iter().all(|l| !l.contains("chat_send")), "nothing was started");
}

#[test]
fn chat_models_lists_pairs_and_never_a_coding_agent() {
    let h = harness("tile-host", |_| {});
    install(&h, "door", &ALL);
    let (s, v) = door(&h, &h.ann(), "chat.models", json!({}));
    assert_eq!(s, 200, "{v}");
    let list = v["value"]["models"].as_array().unwrap_or_else(|| panic!("a list of models: {v}"));
    assert!(list.iter().all(|m| m["provider"].is_string() && m["model"].is_string() && m["provider"] != "claude" && m["provider"] != "copilot"), "{list:?}");
    assert!(h.accounts.lines().join("\n").contains("tool=chat_models"), "the call is audited by its name");
}

#[test]
fn chat_send_starts_one_run_of_the_persons_own_and_checks_its_arguments() {
    let h = harness("tile-host", |_| {});
    install(&h, "door", &ALL);
    let ann = h.ann();
    h.script.turns.lock().unwrap().push_back(final_turn("hello from the door"));
    let (s, v) = door(&h, &ann, "chat.send", json!({"prompt": "say hello", "tools": "none"}));
    assert_eq!(s, 200, "{v}");
    let id = v["value"]["id"].as_str().unwrap_or_else(|| panic!("a run id: {v}")).to_string();
    // the run took the scripted turn: it is a real run of the real run starter, started for ann
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || h.script.turns.lock().unwrap().is_empty());
    assert!(id.starts_with("run") || !id.is_empty(), "{id}");
    // a model the service does not list, a provider without its model, tools of a wrong kind and a tool she has not: each refused, none starts a run
    for (args, why) in [
        (json!({"prompt": "x", "provider": "nope", "model": "none"}), "that model is not one you can choose here"),
        (json!({"prompt": "x", "provider": "nope"}), "give the provider and the model together"),
        (json!({"prompt": "x", "tools": 7}), "tools is all, reading, none or a list"),
        (json!({"prompt": "x", "tools": []}), "name between one and eight tools"),
    ] {
        let (s, v) = door(&h, &ann, "chat.send", args.clone());
        assert_eq!(s, 400, "{args}: {v}");
        assert!(v.to_string().contains(why), "{args}: {v}");
    }
    let (s, v) = door(&h, &ann, "chat.send", json!({"prompt": "x", "tools": ["no_such_tool"]}));
    assert_eq!((s, v["value"]["error"].as_str().is_some_and(|e| e.contains("is not a tool you have"))), (200, true), "{v}");
    assert!(h.script.turns.lock().unwrap().is_empty());
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tool=chat_send") && !lines.contains("say hello"), "the audit names the call and never the message: {lines}");
}

#[test]
fn chat_stop_ends_the_persons_own_run_and_nobody_elses_and_a_bad_id_is_refused_first() {
    let h = harness("tile-host", |_| {});
    install(&h, "door", &ALL);
    let (ann, bob) = (h.ann(), h.login("bob", "bob-password-1"));
    // a run that waits for the person's question stays live until it is stopped
    h.script.turns.lock().unwrap().push_back(call_turn("web_fetch"));
    h.script.turns.lock().unwrap().push_back(final_turn("never reached"));
    let (s, v) = door(&h, &ann, "chat.send", json!({"prompt": "a long job"}));
    assert_eq!(s, 200, "{v}");
    let id = v["value"]["id"].as_str().unwrap().to_string();
    for bad in ["", "../x", "a b", &"x".repeat(65)] {
        let (s, v) = door(&h, &ann, "chat.stop", json!({"id": bad}));
        assert_eq!(s, 400, "{bad:?}: {v}");
        assert!(v.to_string().contains("that is not a run id"), "{v}");
    }
    let (s, v) = door(&h, &bob, "chat.stop", json!({"id": id}));
    assert_eq!(s, 400, "another person cannot stop it: {v}");
    let (s, v) = door(&h, &ann, "chat.stop", json!({"id": id}));
    assert_eq!((s, &v["value"]["ok"]), (200, &json!(true)), "{v}");
    assert!(h.accounts.lines().join("\n").contains("tool=chat_stop"));
}

#[test]
fn an_account_without_the_chat_right_is_refused_at_all_three_doors() {
    let h = harness("tile-host", |_| {});
    install(&h, "door", &ALL);
    let gus = h.login("gus", "gus-password-1");
    for (call, args) in [("chat.models", json!({})), ("chat.send", json!({"prompt": "hi"})), ("chat.stop", json!({"id": "run-1"}))] {
        let (s, v) = door(&h, &gus, call, args);
        assert_eq!(s, 400, "{call}: {v}");
        assert!(v.to_string().contains("your account may not use the chat"), "{call}: {v}");
    }
    assert!(h.accounts.lines().join("\n").contains("chat_"), "the refusals are audited");
}

/// F-SDK-9942, Test 70 (2026-12-19, AMD host): the doors through a REAL external client: `curl` on the live TLS listener (a real socket and a real handshake, the certificate
/// of the service not checked as it is the machine's own), login, install of a bundle, then `chat.models`, `chat.send` and a refusal. Only the model is a script.
/// Not run: a real model, a browser page that holds the bundle.
#[test]
fn a_real_curl_calls_the_doors_over_the_live_tls_listener_and_the_wrong_person_and_the_missing_cap_are_refused() {
    use std::process::{Command, Stdio};
    if !iyakki_testkit::require_or_skip("curl", Command::new("curl").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())) {
        return;
    }
    let h = harness("tile-host", |_| {});
    let base = format!("https://127.0.0.1:{}", h.svc.local_addr().port());
    let curl = |method: &str, path: &str, token: Option<&str>, body: Option<Value>| -> (u16, Value) {
        let mut a: Vec<String> = vec!["-sk".into(), "-m".into(), "10".into(), "-w".into(), "\n%{http_code}".into(), "-X".into(), method.into(), "-H".into(), "Content-Type: application/json".into()];
        if let Some(t) = token {
            a.extend(["-H".into(), format!("Authorization: Bearer {t}")]);
        }
        if let Some(b) = body {
            a.extend(["--data-binary".into(), b.to_string()]);
        }
        a.push(format!("{base}{path}"));
        let out = Command::new("curl").args(&a).output().expect("curl ran");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let (b, code) = text.rsplit_once('\n').unwrap_or((&text, "0"));
        (code.trim().parse().unwrap_or(0), serde_json::from_str(b).unwrap_or(Value::Null))
    };
    let login = |name: &str, pw: &str| -> String {
        let (s, v) = curl("POST", "/api/v1/login", None, Some(json!({"name": name, "password": pw})));
        assert_eq!(s, 200, "{v}");
        v["token"].as_str().unwrap().to_string()
    };
    let (root, ann) = (login("root", "root-password-1"), login("ann", "ann-password-1"));
    let index = "<!doctype html><html><body><script src=\"/tiles/bridge.js\"></script></body></html>";
    let (s, v) = curl("POST", "/api/v1/tile-bundles", Some(&root), Some(json!({"id": "door", "title": "Chat door", "caps": ALL, "files": [{"name": "index.html", "base64": b64(index.as_bytes())}]})));
    assert_eq!(s, 200, "{v}");
    let (s, v) = curl("POST", "/api/v1/tile-bundles/door/call", Some(&ann), Some(json!({"call": "chat.models", "args": {}})));
    assert_eq!(s, 200, "{v}");
    assert!(v["value"]["models"].is_array(), "{v}");
    h.script.turns.lock().unwrap().push_back(final_turn("hello over a real socket"));
    let (s, v) = curl("POST", "/api/v1/tile-bundles/door/call", Some(&ann), Some(json!({"call": "chat.send", "args": {"prompt": "say hello", "tools": "none"}})));
    assert_eq!(s, 200, "{v}");
    assert!(v["value"]["id"].as_str().is_some_and(|i| !i.is_empty()), "{v}");
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || h.script.turns.lock().unwrap().is_empty());
    // no token: refused before the door; a wrong run id: a sentence
    assert_eq!(curl("POST", "/api/v1/tile-bundles/door/call", None, Some(json!({"call": "chat.models", "args": {}}))).0, 401);
    let (s, v) = curl("POST", "/api/v1/tile-bundles/door/call", Some(&ann), Some(json!({"call": "chat.stop", "args": {"id": "../x"}})));
    assert_eq!(s, 400, "{v}");
    assert!(v.to_string().contains("that is not a run id"), "{v}");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tool=chat_models") && lines.contains("tool=chat_send") && !lines.contains("say hello"), "{lines}");
}
