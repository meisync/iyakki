//! F-SDK-7410: the model list of an agent read over its Agent Client Protocol server (`copilot --acp --stdio`), so the chooser shows what THIS plan offers
//! instead of a list that was true on one day. The program is started with two requests on its standard input (`initialize`, then `session/new`), the
//! answer is read line by line (one JSON object per line, as ACP speaks over stdio) and the program is ended when its input ends or at the timeout.
//!
//! What is read: `result.models.availableModels[]` of the `session/new` answer, each with `modelId`, `name` and an optional `description`; the model in use is
//! `result.models.currentModelId`. Nothing is guessed: a line that is not JSON, an answer with no list and an error (for example "authentication
//! required") give an empty list, and the caller then keeps the documented list and shows the sign-in state it already knows. A model id that is not a
//! plain id (see [`valid_model_id`]) is dropped, so a hostile answer cannot put a flag or a path on a command line later.
//! Not run on a real Copilot CLI here: the protocol shape follows the public ACP schema (the `models` field of `session/new` is an ACP extension);
//! the tests run the whole path against a made-up server (a shell script) and the parser against recorded-shape answers.
//! To remove: this file, `ExternalAgent::list_models_acp`, its use in `refresh_now` and `wsexec::run_argv_input`.

use serde_json::{json, Value};

use super::{tidy, valid_model_id, ModelInfo, ModelSource};

/// The two requests to write to the server, one per line: the handshake and a new session in `cwd` (no MCP servers: only the list is wanted).
pub fn script(cwd: &str) -> String {
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": 1, "clientCapabilities": {}}});
    let new = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {"cwd": cwd, "mcpServers": []}});
    format!("{init}\n{new}\n")
}

/// What the server answered: the models of this plan (the one in use first is NOT assumed), or why there are none.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Models(Vec<ModelInfo>),
    /// The server said a sign-in is needed (an `authRequired` style error or an `authMethods` list with no session): the words are the server's, cut.
    SignIn(String),
    /// Nothing usable (not JSON, no list, another error).
    Nothing,
}

/// Read the output of the server.
pub fn parse(stdout: &str) -> Answer {
    let mut auth: Option<String> = None;
    for line in stdout.lines().map(str::trim).filter(|l| l.starts_with('{')) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["id"] == 2 {
            if let Some(list) = v["result"]["models"]["availableModels"].as_array() {
                let mut out: Vec<ModelInfo> = Vec::new();
                for m in list {
                    let Some(id) = m["modelId"].as_str().or_else(|| m["id"].as_str()) else { continue };
                    if !valid_model_id(id) || out.iter().any(|x| x.id == id) {
                        continue;
                    }
                    let label = m["name"].as_str().map(|n| tidy(n, 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| id.to_string());
                    let note = m["description"].as_str().map(|d| tidy(d, 80)).unwrap_or_default();
                    out.push(ModelInfo::new(id, &label, &note, ModelSource::Cli));
                    if out.len() >= 80 {
                        break;
                    }
                }
                return if out.is_empty() { Answer::Nothing } else { Answer::Models(out) };
            }
            if let Some(e) = v["error"]["message"].as_str() {
                let low = e.to_lowercase();
                if low.contains("auth") || low.contains("sign in") || low.contains("login") {
                    auth = Some(tidy(e, 120));
                }
            }
        }
    }
    auth.map(Answer::SignIn).unwrap_or(Answer::Nothing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session_new(models: &str) -> String {
        format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"protocolVersion\":1}}}}\n{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"sessionId\":\"s1\",\"models\":{{\"currentModelId\":\"gpt-6.1-sol\",\"availableModels\":{models}}}}}}}\n")
    }

    // F-SDK-7410 (written before the parser): the plan's list is read from the server's answer.
    #[test]
    fn the_models_of_the_plan_are_read_from_the_session_answer_with_their_names_and_notes() {
        let out = session_new(r#"[{"modelId":"gpt-6.1-sol","name":"GPT 6.1 Sol","description":"fast"},{"modelId":"claude-sonnet-5.5","name":"Claude Sonnet 5.5"},{"modelId":"auto"}]"#);
        let Answer::Models(m) = parse(&out) else { panic!("{:?}", parse(&out)) };
        assert_eq!(m.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["gpt-6.1-sol", "claude-sonnet-5.5", "auto"]);
        assert_eq!((m[0].label.as_str(), m[0].note.as_str(), m[0].source), ("GPT 6.1 Sol", "fast", ModelSource::Cli));
        assert_eq!(m[2].label, "auto", "no name: the id is the label");
    }

    #[test]
    fn a_hostile_or_broken_answer_gives_nothing_a_flag_is_never_an_id_and_a_repeat_is_once() {
        let out = session_new(r#"[{"modelId":"--dangerous","name":"x"},{"modelId":"a b"},{"modelId":"ok"},{"modelId":"ok"},{"name":"no id"},{"modelId":7}]"#);
        let Answer::Models(m) = parse(&out) else { panic!() };
        assert_eq!(m.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["ok"]);
        for bad in ["", "not json\n{broken", "{\"id\":2,\"result\":{}}\n", "{\"id\":2,\"result\":{\"models\":{\"availableModels\":[]}}}\n", "{\"id\":9,\"result\":{\"models\":{\"availableModels\":[{\"modelId\":\"x\"}]}}}\n"] {
            assert_eq!(parse(bad), Answer::Nothing, "{bad:?}");
        }
    }

    #[test]
    fn a_server_that_asks_for_a_sign_in_is_told_apart_from_one_with_nothing_to_say() {
        let out = "{\"jsonrpc\":\"2.0\",\"id\":2,\"error\":{\"code\":-32000,\"message\":\"Authentication required: run copilot login\"}}\n";
        assert!(matches!(parse(out), Answer::SignIn(w) if w.contains("Authentication required")));
        let other = "{\"jsonrpc\":\"2.0\",\"id\":2,\"error\":{\"code\":-32603,\"message\":\"internal error\"}}\n";
        assert_eq!(parse(other), Answer::Nothing);
    }

    #[test]
    fn the_script_is_two_json_lines_the_handshake_then_a_session_in_the_folder() {
        let s = script("/tmp/x");
        let lines: Vec<Value> = s.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!((lines[0]["method"].as_str(), lines[1]["method"].as_str()), (Some("initialize"), Some("session/new")));
        assert_eq!(lines[1]["params"]["cwd"], "/tmp/x");
        assert_eq!(lines[1]["params"]["mcpServers"], json!([]));
    }

    // The whole path against a made-up server: a program that reads its input and answers like the real one would, started the way `refresh_now` starts it.
    #[cfg(unix)]
    #[test]
    fn a_made_up_acp_server_answers_the_script_and_the_list_comes_back_through_the_real_process_path() {
        let answer = r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","models":{"availableModels":[{"modelId":"gpt-6.1-sol","name":"GPT 6.1 Sol"}]}}}"#;
        let sh = format!("read a; read b; printf '%s\\n' '{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{}}}}'; printf '%s\\n' '{answer}'");
        let argv = vec!["sh".to_string(), "-c".to_string(), sh];
        let o = crate::wsexec::run_argv_input(&std::env::temp_dir(), &argv, &[], std::time::Duration::from_secs(10), 64 * 1024, &script("/tmp"));
        assert!(o.ok(), "{o:?}");
        assert!(matches!(parse(&o.stdout), Answer::Models(m) if m.len() == 1 && m[0].id == "gpt-6.1-sol"));
        // a server that never reads its input is ended at the timeout, not waited for
        let slow = vec!["sh".to_string(), "-c".to_string(), "sleep 30".to_string()];
        let o = crate::wsexec::run_argv_input(&std::env::temp_dir(), &slow, &[], std::time::Duration::from_millis(300), 1024, &script("/tmp"));
        assert!(o.timed_out, "{o:?}");
    }
}
