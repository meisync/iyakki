use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use zeroize::Zeroizing;

use super::bridge::{classify, inside, shell_refusal, Bridge, Class, Correlator, Decisions, Gate};
use super::claude_code::ClaudeCode;
use super::copilot::Copilot;
use super::fake::{claude, copilot, texty, tmp};
use super::generic::Generic;
use super::run::{start, RunRequest, SessionMap};
use super::*;
use crate::agent::{Risk, RunEvent, RunHandle, RunLimits, ToolDef, ToolQuestion, Tools, Verdict};
use crate::chat::ToolSpec;
use crate::wsexec::System;

// ------------------------------------------------------------------------------------------------ helpers

#[derive(Default)]
struct Stub {
    ran: Mutex<Vec<String>>,
}

fn def(name: &str, risk: Risk) -> ToolDef {
    ToolDef { spec: ToolSpec { name: name.into(), description: format!("the {name} tool"), schema: json!({"type": "object"}) }, risk, untrusted: false }
}

impl Tools for Stub {
    fn defs(&self) -> Vec<ToolDef> {
        vec![
            def("board_list", Risk::Safe),
            def("board_add", Risk::Ask),
            def("k8s_delete", Risk::Ask),
            def("k8s_apply", Risk::Ask),
            def("vault_request", Risk::Ask),
            def("write_file", Risk::Ask),
            def("delete_file", Risk::Ask),
            def("app_open", Risk::Ask),
            def("app_chat_chat_approvals_set", Risk::Ask),
            def("app_chat_chat_agent_set", Risk::Ask),
            def("app_chat_chat_dictate", Risk::Ask),
            def("app_chat_chat_title_set", Risk::Ask),
            def("chat__chat_approvals_set", Risk::Ask),
            def("tales__tales_pdf", Risk::Ask),
            def("install_status", Risk::Safe),
            def("install_tree", Risk::Safe),
            def("install_start", Risk::Ask),
            def("install_cancel", Risk::Ask),
            def("pdf_info", Risk::Safe),
            def("pdf_open", Risk::Ask),
            def("pdf_create", Risk::Ask),
            def("read_file", Risk::Safe),
            def("browser_open", Risk::Ask),
            def("run_command", Risk::Ask),
        ]
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        self.ran.lock().unwrap().push(format!("{name} {args}"));
        Ok(format!("{name} ran"))
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        format!("{name} {args}")
    }
    fn refusal(&self, name: &str, _args: &Value) -> Option<String> {
        (name == "k8s_apply").then(|| "production is read-only".to_string())
    }
}

type Log = Arc<Mutex<Vec<String>>>;

struct Rig {
    ws: PathBuf,
    dir: PathBuf,
    audit: Log,
    sessions: Log,
    usage: Arc<Mutex<Vec<(String, String, u64, u64)>>>,
    stub: Arc<Stub>,
}

impl Rig {
    fn new(tag: &str) -> Rig {
        let dir = tmp(tag);
        let ws = dir.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        Rig { ws: ws.canonicalize().unwrap(), dir, audit: Default::default(), sessions: Default::default(), usage: Default::default(), stub: Arc::new(Stub::default()) }
    }

    fn request(&self, agent: Arc<dyn ExternalAgent>, prompt: &str) -> RunRequest {
        let (audit, sessions, usage) = (self.audit.clone(), self.sessions.clone(), self.usage.clone());
        RunRequest {
            agent,
            workspace: self.ws.clone(),
            prompt: prompt.into(),
            system: Arc::new(|| "PROJECT STATE\nstate here".into()),
            model: String::new(),
            resume: None,
            tools: self.stub.clone(),
            limits: RunLimits { approval_timeout: Duration::from_secs(5), max_seconds: 30, ..Default::default() },
            allow_auto: false,
            key: None,
            audit: Arc::new(move |k, d| audit.lock().unwrap().push(format!("{k} {d}"))),
            exe: PathBuf::from("/nonexistent/iyakki"),
            on_session: Arc::new(move |s| sessions.lock().unwrap().push(s.to_string())),
            on_usage: Arc::new(move |p, m, i, o| usage.lock().unwrap().push((p.into(), m.into(), i, o))),
            no_tools: false,
            hands_off: None,
            boxes: Default::default(),
            claude_folder: None,
            fresh_prompt: None,
        }
    }

    fn claude(&self) -> Arc<dyn ExternalAgent> {
        let p = claude(&self.dir);
        Arc::new(ClaudeCode::new(AgentCfg { command: p.display().to_string(), ..Default::default() }))
    }

    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("args.txt")).unwrap().lines().map(str::to_string).collect()
    }
}

fn collect(h: &RunHandle) -> Vec<RunEvent> {
    let mut v = vec![];
    while let Ok(e) = h.events.recv_timeout(Duration::from_secs(20)) {
        let end = matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. } | RunEvent::Stopped { .. });
        v.push(e);
        if end {
            return v;
        }
    }
    panic!("the run never ended: {v:?}");
}

fn failed(ev: &[RunEvent]) -> String {
    ev.iter().find_map(|e| if let RunEvent::Failed { error } = e { Some(error.clone()) } else { None }).unwrap_or_else(|| panic!("no failure in {ev:?}"))
}

// ------------------------------------------------------------------------------------------------ detection

#[test]
fn detection_reports_installed_version_and_sign_in_state() {
    let rig = Rig::new("detect");
    let a = rig.claude();
    let s = detect(a.as_ref(), &System, &rig.ws);
    assert!(s.installed && s.ready() && s.version.contains("2.1.999"), "{s:?}");
    assert_eq!(s.auth, Auth::SignedIn("claude.ai".into()));
    assert_eq!((s.mode, s.chip.as_str()), (Mode::Bridged, "ready"));
    // signed out: the chip says so and the fix names the vendor's own login command
    std::fs::write(rig.dir.join("signedout"), "").unwrap();
    let s = detect(a.as_ref(), &System, &rig.ws);
    assert!(s.installed && !s.ready() && s.auth == Auth::SignedOut && s.chip == "sign in", "{s:?}");
    assert!(s.fix.contains("auth login") && s.fix.contains("never sees your password"), "{}", s.fix);
    // a key from the vault counts as signed in
    let keyed: Arc<dyn ExternalAgent> = Arc::new(ClaudeCode::new(AgentCfg { command: a.program(), key_ref: "vault:anthropic".into(), ..Default::default() }));
    assert_eq!(detect(keyed.as_ref(), &System, &rig.ws).auth, Auth::Key);
    // not installed: nothing is started, the fix shows the exact install command
    let none = ClaudeCode::new(AgentCfg { command: "/nonexistent/claude-xyz".into(), ..Default::default() });
    let s = detect(&none, &System, &rig.ws);
    assert!(!s.installed && !s.ready() && s.chip == "not installed", "{s:?}");
    assert!(s.fix.contains("npm install -g @anthropic-ai/claude-code") && s.fix.contains("asks first"), "{}", s.fix);
}

#[test]
fn copilot_and_custom_agents_are_detected_and_honest_about_what_they_can_be_held_to() {
    let rig = Rig::new("detect2");
    // the sign-in check reads $HOME/.copilot: give it a home of its own with an empty .copilot folder (no config.json: "cannot say"),
    // so the answer does not depend on whoever runs the tests (with no ~/.copilot at all the check says SignedOut)
    let home = rig.dir.join("copilot-home");
    std::fs::create_dir_all(home.join(".copilot")).unwrap();
    let c = Copilot::new(AgentCfg { command: copilot(&rig.dir).display().to_string(), env: vec![("HOME".into(), home.display().to_string()), ("COPILOT_GITHUB_TOKEN".into(), String::new()), ("GH_TOKEN".into(), String::new()), ("GITHUB_TOKEN".into(), String::new())], ..Default::default() });
    let s = detect(&c, &System, &rig.ws);
    assert!(s.installed && s.version.contains("1.0.0") && s.auth == Auth::Unknown && s.mode == Mode::Bridged, "{s:?}");
    assert!(Copilot::new(AgentCfg { advisor_only: true, ..Default::default() }).mode() == Mode::Advisor);
    assert!(Mode::Advisor.label().contains("you apply edits"));
    let g = Generic::new(CustomCfg { id: "aider".into(), name: "Aider".into(), command: "no-such-aider-xyz --yes".into(), ..Default::default() });
    let s = detect(&g, &System, &rig.ws);
    assert!(!s.installed && s.fix.contains("no-such-aider-xyz"), "{s:?}");
    assert_eq!(g.id(), "custom:aider");
}

#[test]
fn settings_validate_and_the_model_list_names_agents() {
    let mut a = AgentsCfg::default();
    assert!(a.validate().is_ok());
    assert!(!a.claude.allow_auto && !a.copilot.allow_auto, "Auto is off until the person turns them on");
    a.custom.push(CustomCfg { id: "bad id".into(), command: "x".into(), ..Default::default() });
    assert!(a.validate().is_err());
    a.custom[0].id = "aider".into();
    a.custom[0].key_env = "lower".into();
    assert!(a.validate().is_err());
    a.custom[0].key_env = "OPENAI_API_KEY".into();
    assert!(a.validate().is_ok());
    a.claude.key_ref = "plain-key".into();
    assert!(a.validate().unwrap_err().contains("vault"), "a key can only come from the vault");
    assert_eq!(provider_of("claude-code"), "agent:claude-code");
    assert_eq!(agent_of("agent:copilot"), Some("copilot"));
    assert_eq!(agent_of("ollama"), None);
    assert!(a.agent("custom:aider").is_some() && a.agent("custom:nope").is_none() && a.agent("copilot").is_some());
    assert_eq!(a.all().len(), 3);
    // it round-trips through the settings file
    let mut s = crate::settings::Settings::default();
    s.agents = AgentsCfg::default();
    s.agents.custom.push(CustomCfg { id: "x".into(), command: "x {prompt}".into(), ..Default::default() });
    let back: crate::settings::Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.agents, s.agents);
}

// ------------------------------------------------------------------------------------------------ event mapping

#[test]
fn claude_stream_json_lines_become_events() {
    let a = ClaudeCode::new(AgentCfg::default());
    let mut st = ParseState::default();
    let p = |l: &str, st: &mut ParseState| a.parse_line(l, st);
    assert_eq!(p(r#"{"type":"system","subtype":"init","session_id":"s1","model":"m1"}"#, &mut st), vec![Ev::Init { session: "s1".into(), model: "m1".into() }]);
    assert_eq!(p(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hel"}}}"#, &mut st), vec![Ev::Delta("Hel".into())]);
    assert_eq!(p(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"lo"}}}"#, &mut st), vec![Ev::Delta("Hello".into())]);
    assert_eq!(p(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}}}"#, &mut st), vec![Ev::Thinking("hm".into())]);
    let evs = p(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello"},{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"a"}}]}}"#, &mut st);
    assert_eq!(evs[0], Ev::Text("Hello".into()));
    assert!(matches!(&evs[1], Ev::ToolUse { id, name, .. } if id == "t1" && name == "Edit"));
    assert!(st.partial.is_empty(), "the partial text is replaced by the whole message");
    // the same tool_use again (a second message carrying it) is not announced twice
    assert!(p(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Edit","input":{}}]}}"#, &mut st).is_empty());
    assert_eq!(p(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":[{"type":"text","text":"ok"}],"is_error":true}]}}"#, &mut st), vec![Ev::ToolResult { id: "t1".into(), ok: false, text: "ok".into() }]);
    let done = p(r#"{"type":"result","subtype":"success","is_error":false,"result":"fin","session_id":"s1","total_cost_usd":0.5,"usage":{"input_tokens":10,"cache_read_input_tokens":5,"output_tokens":3}}"#, &mut st);
    assert_eq!(done, vec![Ev::Done { ok: true, text: "fin".into(), session: Some("s1".into()), cost_usd: Some(0.5), input: 15, output: 3, cached: 5, error: None }]);
    // a line that is not JSON is a note, never a crash
    assert!(matches!(p("garbage {", &mut st).as_slice(), [Ev::Note(_)]));
    assert_eq!(st.bad_lines, 1);
    let err = p(r#"{"type":"result","subtype":"error_max_turns","is_error":true,"result":""}"#, &mut st);
    assert!(matches!(&err[0], Ev::Done { ok: false, error: Some(e), .. } if e == "error_max_turns"));
}

#[test]
fn a_claude_run_streams_text_thinking_and_tool_blocks_and_records_the_vendors_numbers() {
    let rig = Rig::new("run");
    let h = start(rig.request(rig.claude(), "list the files"));
    let ev = collect(&h);
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Delta { text } if text == "Looking now.")), "{ev:?}");
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Thinking { text, .. } if text == "plan it")));
    // the text that came before the tool call travels with it, like the built-in assistant's turn
    let model = ev.iter().find_map(|e| if let RunEvent::Model { text, calls } = e { Some((text.clone(), calls.clone())) } else { None }).expect("a tool turn");
    assert_eq!(model.0, "Looking now.");
    assert_eq!((model.1[0].id.as_str(), model.1[0].name.as_str()), ("toolu_1", "Bash"));
    assert!(ev.iter().any(|e| matches!(e, RunEvent::ToolResult { id, name, ok: true, text } if id == "toolu_1" && name == "Bash" && text == "a.txt")));
    // IYAKKI's own tools are shown under their own names
    assert!(ev.iter().any(|e| matches!(e, RunEvent::ToolResult { name, text, .. } if name == "board_list" && text == "B-1 open")), "{ev:?}");
    let usage = ev.iter().find_map(|e| if let RunEvent::Usage { tokens, cost_cents, .. } = e { Some((*tokens, *cost_cents)) } else { None }).unwrap();
    assert_eq!(usage.0, 160, "100 + 20 new input and 40 output; the 30 cache-read tokens are not counted again");
    assert!((usage.1 - 1.23).abs() < 1e-9, "{usage:?}");
    assert!(matches!(ev.last().unwrap(), RunEvent::Final { text } if text == "Done: found a.txt"));
    assert_eq!(*rig.usage.lock().unwrap(), vec![("Claude Code".to_string(), "claude-sonnet-x".to_string(), 150, 40)]);
    assert_eq!(*rig.sessions.lock().unwrap().first().unwrap(), "sess-1");
    let log = rig.audit.lock().unwrap().join("\n");
    assert!(log.contains("extagent.start Claude Code"), "{log}");
}

#[test]
fn the_next_message_resumes_the_vendor_session_and_the_flags_hold_the_agent_to_the_workspace() {
    let rig = Rig::new("resume");
    let mut r = rig.request(rig.claude(), "continue please");
    r.resume = Some("sess-1".into());
    r.model = "sonnet".into();
    collect(&start(r));
    let a = rig.args();
    let has = |k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
    assert!(has("--resume", "sess-1") && has("--model", "sonnet"), "{a:?}");
    for f in ["-p", "--verbose", "--include-partial-messages", "--strict-mcp-config"] {
        assert!(a.iter().any(|x| x == f), "{f} in {a:?}");
    }
    assert!(has("--output-format", "stream-json") && has("--permission-prompt-tool", "mcp__iyakki__approve") && has("--permission-mode", "default"), "{a:?}");
    assert!(a.iter().any(|x| x == "--allowedTools=mcp__iyakki__*"));
    let dis = a.iter().find(|x| x.starts_with("--disallowedTools=")).expect("raw cluster commands are denied");
    for p in ["Bash(kubectl *)", "Bash(k3s *)", "Bash(kubeadm *)", "Bash(docker rm *)", "Bash(sudo *)"] {
        assert!(dis.contains(p), "{p} in {dis}");
    }
    // long foreground commands are refused so the agent turns to job_start (its instructions say the same)
    for p in ["Bash(cargo build *)", "Bash(npm install *)", "Bash(docker build *)", "Bash(make *)"] {
        assert!(dis.contains(p), "{p} in {dis}");
    }
    // only the workspace is added; the working folder is the workspace
    let adds: Vec<&String> = a.windows(2).filter(|w| w[0] == "--add-dir").map(|w| &w[1]).collect();
    assert_eq!(adds, vec![&rig.ws.display().to_string()]);
    assert_eq!(std::fs::read_to_string(rig.dir.join("cwd.txt")).unwrap().trim(), rig.ws.display().to_string());
    // the PROJECT STATE and the rules (board ids, do it yourself, history) reach the agent as the system prompt
    let sys = &a[a.iter().position(|x| x == "--append-system-prompt").unwrap() + 1..].join("\n");
    assert!(sys.contains("PROJECT STATE") && sys.contains("B-<n>") && sys.contains("Do the work yourself") && sys.contains("history_search"), "{sys}");
    // the MCP config is a file in a private folder and says to start IYAKKI with --mcp-tools
    let cfg_path = &a[a.iter().position(|x| x == "--mcp-config").unwrap() + 1];
    assert!(cfg_path.contains("iyakki-ext-"), "{cfg_path}");
    assert!(!Path::new(cfg_path).exists(), "the socket folder is removed when the run ends");
    // the request is the last argument, after `--`
    assert_eq!(a.last().unwrap(), "continue please");
    assert_eq!(a[a.len() - 2], "--");
}

#[test]
fn an_api_key_travels_only_in_the_environment_and_nothing_inherited_leaks() {
    let rig = Rig::new("key");
    let env_guard = iyakki_testkit::EnvGuard::set(&[("GH_TOKEN", Some("host-gh-token-should-not-pass"))]); // the process-wide state is shared with the other tests of this run: the kit's lock and restore
    let mut r = rig.request(rig.claude(), "use the key");
    r.key = Some(Zeroizing::new("sk-ant-TESTSECRET-123".into()));
    let ev = collect(&start(r));
    drop(env_guard);
    let env = std::fs::read_to_string(rig.dir.join("env.txt")).unwrap();
    assert!(env.contains("ANTHROPIC_API_KEY=sk-ant-TESTSECRET-123"), "the child gets the key");
    assert!(!env.contains("host-gh-token"), "the person's other tokens are not inherited");
    assert!(!rig.args().join(" ").contains("TESTSECRET"), "never in the arguments");
    assert!(!format!("{ev:?}").contains("TESTSECRET"), "never in the events");
    assert!(!rig.audit.lock().unwrap().join("\n").contains("TESTSECRET"), "never in the audit");
}

#[test]
fn stop_kills_the_whole_process_group() {
    let rig = Rig::new("cancel");
    let h = start(rig.request(rig.claude(), "HANG forever"));
    let end = std::time::Instant::now() + Duration::from_secs(60);
    while !(rig.dir.join("child.pid").exists() && rig.dir.join("leader.pid").exists()) && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let leader: u32 = std::fs::read_to_string(rig.dir.join("leader.pid")).unwrap().trim().parse().unwrap();
    let child: u32 = std::fs::read_to_string(rig.dir.join("child.pid")).unwrap().trim().parse().unwrap();
    assert!(proc::group_alive(leader), "the group is running");
    h.cancel();
    let ev = collect(&h);
    assert!(matches!(ev.last().unwrap(), RunEvent::Stopped { .. }), "{ev:?}");
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while proc::group_alive(leader) && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!proc::group_alive(leader), "the group is gone");
    // the sleep the script started is not left behind (not a zombie either: the group was reaped)
    assert!(!Path::new(&format!("/proc/{child}")).exists() || std::fs::read_to_string(format!("/proc/{child}/stat")).map_or(true, |s| s.contains(") Z ") || s.contains(") X ")), "child {child} still running");
}

#[test]
fn a_timeout_stops_the_agent_with_a_plain_message() {
    let rig = Rig::new("timeout");
    let mut r = rig.request(rig.claude(), "HANG");
    r.limits.max_seconds = 1;
    let ev = collect(&start(r));
    assert!(failed(&ev).contains("time limit"), "{ev:?}");
}

// ------------------------------------------------------------------------------------------------ failures

#[test]
fn failures_are_explained_with_the_fix_never_silent() {
    let rig = Rig::new("fail");
    let f = |word: &str| failed(&collect(&start(rig.request(rig.claude(), word))));
    let m = f("AUTHFAIL");
    assert!(m.contains("not signed in") && m.contains("auth login"), "{m}");
    assert!(f("RATE").contains("rate limited"));
    assert!(f("NETDOWN").contains("network"));
    let m = f("EMPTY");
    assert!(m.contains("without an answer"), "{m}");
    let m = f("RESULTERR");
    assert!(m.contains("not signed in"), "{m}");
    // not installed: the exact install command, no empty chat
    let gone: Arc<dyn ExternalAgent> = Arc::new(ClaudeCode::new(AgentCfg { command: "/nonexistent/claude-xyz".into(), ..Default::default() }));
    let m = failed(&collect(&start(rig.request(gone, "hello"))));
    assert!(m.contains("not installed") && m.contains("npm install -g @anthropic-ai/claude-code"), "{m}");
}

#[test]
fn bytes_that_are_not_utf8_and_lines_that_are_not_json_do_not_stop_the_run() {
    let rig = Rig::new("bytes");
    let ev = collect(&start(rig.request(rig.claude(), "BADBYTES")));
    assert!(matches!(ev.last().unwrap(), RunEvent::Final { text } if text == "Done: found a.txt"), "{ev:?}");
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Note { text } if text.contains("not JSON"))));
}

// ------------------------------------------------------------------------------------------------ the other agents

#[test]
fn copilot_set_to_advisor_only_has_no_write_or_shell_and_reports_what_it_changed_anyway() {
    let rig = Rig::new("copilot");
    let a: Arc<dyn ExternalAgent> = Arc::new(Copilot::new(AgentCfg { command: copilot(&rig.dir).display().to_string(), advisor_only: true, ..Default::default() }));
    let ev = collect(&start(rig.request(a.clone(), "how do I count words")));
    assert!(matches!(ev.last().unwrap(), RunEvent::Final { text } if text == "Use a HashMap."), "{ev:?}");
    let a_ = rig.args();
    for f in ["--output-format=json", "--no-ask-user", "--deny-tool=write", "--deny-tool=shell", "-p"] {
        assert!(a_.iter().any(|x| x == f), "{f} in {a_:?}");
    }
    assert!(a_.iter().all(|x| !x.contains("allow-all") && !x.contains("yolo") && !x.contains("--additional-mcp-config") && !x.contains("--allow-tool")), "{a_:?}");
    assert!(a_.iter().any(|x| x == "--available-tools=view,glob,grep"), "only the read tools: {a_:?}");
    assert!(a_.iter().any(|x| x == &format!("--add-dir={}", rig.ws.display())));
    assert!(!ev.iter().any(|e| matches!(e, RunEvent::Note { text } if text.contains("changed files"))));
    // an agent that writes anyway is reported, not hidden
    let ev = collect(&start(rig.request(a, "SNEAKY please")));
    let note = ev.iter().find_map(|e| if let RunEvent::Note { text } = e { Some(text.clone()) } else { None }).expect("a note about the file");
    assert!(note.contains("without IYAKKI's approval") && note.contains("changed sneaky.txt"), "{note}");
}

#[test]
fn a_custom_text_command_gets_the_request_on_stdin_or_in_place_of_the_placeholder() {
    let rig = Rig::new("generic");
    let path = texty(&rig.dir).display().to_string();
    let by_stdin: Arc<dyn ExternalAgent> = Arc::new(Generic::new(CustomCfg { id: "t".into(), name: "Texty".into(), command: format!("{path} --stdin"), key_env: "TEXTY_KEY".into(), ..Default::default() }));
    let mut r = rig.request(by_stdin, "explain this");
    r.key = Some(Zeroizing::new("custom-secret".into()));
    let ev = collect(&start(r));
    assert!(matches!(ev.last().unwrap(), RunEvent::Final { text } if text.trim() == "first line\nsecond line"), "{ev:?}");
    assert!(std::fs::read_to_string(rig.dir.join("stdin.txt")).unwrap().contains("explain this"));
    assert!(!rig.args().join(" ").contains("custom-secret"));
    let by_arg: Arc<dyn ExternalAgent> = Arc::new(Generic::new(CustomCfg { id: "t".into(), command: format!("{path} --ask \"{{prompt}}\""), ..Default::default() }));
    collect(&start(rig.request(by_arg, "what is rust")));
    let a = rig.args();
    assert_eq!(a[0], "--ask");
    let rest = a[1..].join("\n");
    assert!(rest.contains("what is rust") && rest.contains("PROJECT STATE"), "{a:?}");
}

#[test]
fn vendor_session_ids_are_kept_per_chat_and_agent() {
    let dir = tmp("sessions");
    let m = SessionMap::open(&dir.join("ext-sessions.json"));
    assert_eq!(m.get("chat1", "claude-code"), None);
    m.set("chat1", "claude-code", "abc");
    m.set("chat1", "copilot", "def");
    m.set("chat2", "claude-code", "ghi");
    assert_eq!(m.get("chat1", "claude-code").as_deref(), Some("abc"));
    assert_eq!(SessionMap::open(&dir.join("ext-sessions.json")).get("chat2", "claude-code").as_deref(), Some("ghi"));
    m.forget_chat("chat1");
    assert_eq!((m.get("chat1", "claude-code"), m.get("chat1", "copilot")), (None, None));
    assert_eq!(m.get("chat2", "claude-code").as_deref(), Some("ghi"));
}

// ------------------------------------------------------------------------------------------------ the policy bridge

struct Bench {
    gate: Arc<Gate>,
    rx: Receiver<RunEvent>,
    dtx: Sender<(String, Verdict)>,
    audit: Log,
    ws: PathBuf,
    stub: Arc<Stub>,
}

fn bench(auto: bool) -> Bench {
    let rig = Rig::new("gate");
    let (etx, rx) = channel();
    let (dtx, drx) = channel();
    let log: Log = Default::default();
    let l2 = log.clone();
    let gate = Arc::new(Gate::new(rig.stub.clone(), auto, etx, Decisions::new(drx), Arc::new(Correlator::default()), Arc::new(AtomicBool::new(false)), Duration::from_secs(5), "Claude Code", Arc::new(move |k, d| l2.lock().unwrap().push(format!("{k} {d}"))), &rig.ws, 12_000));
    Bench { gate, rx, dtx, audit: log, ws: rig.ws.clone(), stub: rig.stub.clone() }
}

fn ask_in_thread(g: &Arc<Gate>, input: Value) -> std::thread::JoinHandle<Value> {
    let g = g.clone();
    std::thread::spawn(move || g.approve(&input))
}

fn next_approval(b: &Bench) -> (String, String, String) {
    loop {
        match b.rx.recv_timeout(Duration::from_secs(5)).expect("an approval card") {
            RunEvent::Approval { id, summary, detail, .. } => return (id, summary, detail),
            _ => continue,
        }
    }
}

#[test]
fn a_permission_prompt_becomes_an_approval_card_and_the_answer_reaches_the_cli() {
    let b = bench(false);
    let file = b.ws.join("src.txt").display().to_string();
    let h = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "toolu_9", "input": {"file_path": file, "content": "hello"}}));
    let (id, summary, detail) = next_approval(&b);
    assert_eq!(id, "toolu_9", "the card carries the tool_use id so it sits under the tool block");
    assert!(summary.contains("Claude Code wants to change src.txt") && detail.contains("hello"), "{summary} / {detail}");
    b.dtx.send((id, Verdict::Approve)).unwrap();
    let r = h.join().unwrap();
    assert_eq!(r["behavior"], "allow");
    assert_eq!(r["updatedInput"]["content"], "hello");
    // denied
    let h = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "toolu_10", "input": {"file_path": "x.txt", "content": "c"}}));
    let (id, ..) = next_approval(&b);
    b.dtx.send((id, Verdict::Deny)).unwrap();
    let r = h.join().unwrap();
    assert_eq!(r["behavior"], "deny");
    assert!(r["message"].as_str().unwrap().contains("Do not retry"));
    let log = b.audit.lock().unwrap().join("\n");
    assert!(log.contains("Claude Code: Write approved by user") && log.contains("Claude Code: Write denied by user"), "{log}");
}

#[test]
fn edits_are_confined_to_the_workspace_and_iyakki_internals_are_off_limits() {
    let b = bench(false);
    let deny = |tool: &str, input: Value| -> String {
        let r = b.gate.approve(&json!({"tool_name": tool, "tool_use_id": "t", "input": input}));
        assert_eq!(r["behavior"], "deny", "{r}");
        r["message"].as_str().unwrap().to_string()
    };
    assert!(deny("Write", json!({"file_path": "/etc/passwd", "content": "x"})).contains("outside this chat's work folder"));
    assert!(deny("Edit", json!({"file_path": "../escape.txt", "old_string": "a", "new_string": "b"})).contains("outside this chat's work folder"));
    assert!(deny("Write", json!({"file_path": ".iyakki/features.json", "content": "x"})).contains("board_*"));
    assert!(deny("Write", json!({"file_path": ".git/config", "content": "x"})).contains(".git"));
    assert!(deny("Read", json!({"file_path": "/home/someone/.ssh/id_rsa"})).contains("outside this chat's work folder"));
    assert!(deny("Read", json!({"file_path": ".iyakki/secrets.json"})).contains(".iyakki"));
    // a symbolic link that points out of the workspace does not get around it
    let out = tmp("outside");
    std::os::unix::fs::symlink(&out, b.ws.join("link")).unwrap();
    assert!(deny("Write", json!({"file_path": "link/evil.txt", "content": "x"})).contains("outside this chat's work folder"));
    // reading bug reports and evidence is allowed without a card
    for p in [".iyakki/bugs/B-1.json", ".iyakki/evidence/shot.png", "README.md"] {
        assert_eq!(b.gate.approve(&json!({"tool_name": "Read", "tool_use_id": "t", "input": {"file_path": p}}))["behavior"], "allow", "{p}");
    }
    assert!(deny("AskUserQuestion", json!({})).contains("chat"));
    assert!(inside(&b.ws, Path::new("a/../b.txt")).is_some() && inside(&b.ws, Path::new("../x")).is_none());
}

#[test]
fn raw_cluster_and_destructive_shell_commands_are_refused_and_the_rest_asks() {
    for cmd in ["kubectl get pods", "sudo apt install x", "cd x && kubectl delete ns y", "echo hi; k3s server", "FOO=1 kubeadm reset", "docker rm -f web", "podman system prune -a", "/usr/local/bin/kubectl apply -f x", "helm install a b", "x | env kubectl get nodes"] {
        assert!(shell_refusal(cmd).is_some(), "{cmd} must be refused");
    }
    for cmd in ["ls -la", "cargo test -p iyakki-agent", "git status", "docker ps", "echo kubectl"] {
        assert!(shell_refusal(cmd).is_none(), "{cmd} may be asked about");
    }
    assert!(shell_refusal("kubectl get pods").unwrap().contains("k8s_"), "the refusal names the tools to use instead");
    let b = bench(false);
    let r = b.gate.approve(&json!({"tool_name": "Bash", "tool_use_id": "b1", "input": {"command": "kubectl delete ns prod"}}));
    assert_eq!(r["behavior"], "deny");
    assert!(b.rx.try_recv().is_ok_and(|e| matches!(e, RunEvent::Decision { approved: false, ref by, .. } if by == "policy")), "no card is shown for a policy refusal");
    let dis = ClaudeCode::disallowed();
    assert!(dis.contains("Bash(kubectl *)") && dis.contains("Bash(docker rm *)"));
    assert!(matches!(classify("Bash", &json!({"command": "ls"}), Path::new("/w")), Class::Ask { hard: false, .. }));
    assert!(matches!(classify("Bash", &json!({"command": "rm -rf build"}), Path::new("/w")), Class::Ask { hard: true, .. }));
    assert!(matches!(classify("Bash", &json!({"command": "cat /etc/hosts"}), Path::new("/w")), Class::Ask { hard: true, .. }));
}

#[test]
fn auto_answers_the_agents_prompts_except_what_hard_ask_names() {
    let b = bench(true);
    // an edit in the workspace runs without a card
    let r = b.gate.approve(&json!({"tool_name": "Edit", "tool_use_id": "e1", "input": {"file_path": "a.rs", "old_string": "a", "new_string": "b"}}));
    assert_eq!(r["behavior"], "allow");
    let r = b.gate.approve(&json!({"tool_name": "Bash", "tool_use_id": "e2", "input": {"command": "cargo test"}}));
    assert_eq!(r["behavior"], "allow");
    assert!(b.audit.lock().unwrap().iter().any(|l| l.contains("Claude Code: Bash approved by auto-approved")));
    // a destructive command still asks
    let h = ask_in_thread(&b.gate, json!({"tool_name": "Bash", "tool_use_id": "e3", "input": {"command": "rm -rf build"}}));
    let (id, summary, _) = next_approval(&b);
    assert!(summary.contains("rm -rf build"));
    b.dtx.send((id, Verdict::Deny)).unwrap();
    assert_eq!(h.join().unwrap()["behavior"], "deny");
    // and an unknown tool of the agent asks too
    let h = ask_in_thread(&b.gate, json!({"tool_name": "SomethingNew", "tool_use_id": "e4", "input": {}}));
    let (id, ..) = next_approval(&b);
    b.dtx.send((id, Verdict::Approve)).unwrap();
    assert_eq!(h.join().unwrap()["behavior"], "allow");
}

fn rpc(conn: &mut UnixStream, rd: &mut BufReader<UnixStream>, id: u64, method: &str, params: Value) -> Value {
    writeln!(conn, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
    let mut line = String::new();
    rd.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

#[test]
fn an_mcp_tool_call_goes_through_the_policy_the_approval_and_the_audit_log() {
    let b = bench(false);
    let bridge = Bridge::start(b.gate.clone(), Path::new("/opt/iyakki/iyakki")).unwrap();
    let cfg: Value = serde_json::from_str(&std::fs::read_to_string(&bridge.config).unwrap()).unwrap();
    let srv = &cfg["mcpServers"]["iyakki"];
    assert_eq!(srv["command"], "/opt/iyakki/iyakki");
    assert_eq!(srv["args"][0], "--mcp-tools");
    let token = srv["env"]["IYAKKI_MCP_TOKEN"].as_str().unwrap().to_string();
    assert!(!srv["args"].to_string().contains(&token), "the token is in the environment, not the arguments");
    // a connection without the token is dropped
    let mut bad = UnixStream::connect(&bridge.sock).unwrap();
    writeln!(bad, "wrong").unwrap();
    writeln!(bad, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    bad.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
    assert_eq!(BufReader::new(bad).lines().next().map(|l| l.is_ok_and(|s| !s.is_empty())), None, "no answer for a stranger");
    // the real thing
    let mut conn = UnixStream::connect(&bridge.sock).unwrap();
    writeln!(conn, "{token}").unwrap();
    let mut rd = BufReader::new(conn.try_clone().unwrap());
    let init = rpc(&mut conn, &mut rd, 1, "initialize", json!({"protocolVersion": "2025-03-26"}));
    assert_eq!(init["result"]["serverInfo"]["name"], "iyakki");
    let list = rpc(&mut conn, &mut rd, 2, "tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for n in ["board_list", "board_add", "k8s_delete", "run_command", "approve", "browser_open"] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    for n in ["vault_request", "write_file", "browser_bookmark_add"] {
        assert!(!names.contains(&n), "{n} is not offered: {names:?}");
    }
    // safe: runs at once
    let r = rpc(&mut conn, &mut rd, 3, "tools/call", json!({"name": "board_list", "arguments": {}}));
    assert_eq!(r["result"]["content"][0]["text"], "board_list ran");
    // a policy refusal is the tool's answer, nobody is asked
    let r = rpc(&mut conn, &mut rd, 4, "tools/call", json!({"name": "k8s_apply", "arguments": {}}));
    assert_eq!((r["result"]["isError"].as_bool(), r["result"]["content"][0]["text"].as_str()), (Some(true), Some("production is read-only")));
    assert!(!b.stub.ran.lock().unwrap().iter().any(|c| c.starts_with("k8s_apply")));
    // asks: a card, then the call runs only after the person says yes
    writeln!(conn, "{}", json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "board_add", "arguments": {"title": "x"}, "_meta": {"claudecode/toolUseId": "toolu_77"}}})).unwrap();
    let (id, ..) = next_approval(&b);
    assert_eq!(id, "toolu_77");
    assert!(!b.stub.ran.lock().unwrap().iter().any(|c| c.starts_with("board_add")), "not run before the answer");
    b.dtx.send((id, Verdict::Approve)).unwrap();
    let mut line = String::new();
    rd.read_line(&mut line).unwrap();
    let r: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(r["result"]["content"][0]["text"], "board_add ran");
    // hard_ask: a destructive tool asks and a denial is reported as an error
    writeln!(conn, "{}", json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "k8s_delete", "arguments": {}}})).unwrap();
    let (id, ..) = next_approval(&b);
    b.dtx.send((id, Verdict::Deny)).unwrap();
    line.clear();
    rd.read_line(&mut line).unwrap();
    let r: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(r["result"]["isError"], true);
    assert!(!b.stub.ran.lock().unwrap().iter().any(|c| c.starts_with("k8s_delete")));
    // and the agent's own prompt tool is on the same socket
    let r = rpc(&mut conn, &mut rd, 7, "tools/call", json!({"name": "approve", "arguments": {"tool_name": "Bash", "input": {"command": "kubectl get pods"}, "tool_use_id": "t"}}));
    let verdict: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(verdict["behavior"], "deny");
    let log = b.audit.lock().unwrap().join("\n");
    assert!(log.contains("extagent.tool Claude Code: board_list ok") && log.contains("extagent.decision Claude Code: board_add approved by user") && log.contains("extagent.decision Claude Code: k8s_delete denied by user") && log.contains("extagent.refused Claude Code: Bash"), "{log}");
    let dir = bridge.sock.parent().unwrap().to_path_buf();
    drop(bridge);
    assert!(!dir.exists(), "the socket folder is removed");
}

#[test]
fn auto_is_off_for_an_agent_until_the_person_allows_it() {
    let rig = Rig::new("autooff");
    let mut r = rig.request(rig.claude(), "list");
    r.limits.auto = true; // the chat is in Auto, this agent is not allowed to use it
    let ev = collect(&start(r));
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Note { text } if text.contains("Auto is off for Claude Code"))), "{ev:?}");
    let mut r = rig.request(rig.claude(), "list");
    r.limits.auto = true;
    r.allow_auto = true;
    let ev = collect(&start(r));
    assert!(!ev.iter().any(|e| matches!(e, RunEvent::Note { text } if text.contains("Auto is off"))));
}

// ------------------------------------------------------------------------------------------------ models

#[test]
fn each_agent_ships_its_documented_models_labelled_as_the_built_in_list() {
    let c = ClaudeCode::new(AgentCfg::default());
    let ids: Vec<String> = c.builtin_models().into_iter().map(|m| m.id).collect();
    assert_eq!(&ids[..4], ["", "sonnet", "opus", "haiku"], "Default, Sonnet, Opus, Haiku come first: {ids:?}");
    let all = c.builtin_models();
    assert!(all.iter().all(|m| m.source == ModelSource::BuiltIn && m.available.is_none()), "nothing is guessed about a plan");
    assert!(all[0].label.starts_with("Default") && all[1].note.contains("daily coding"), "{all:?}");
    assert_eq!(ModelSource::BuiltIn.label(), "built-in list");
    assert!(BUILTIN_VERIFIED.starts_with("2026-"), "the date the lists were checked");
    // Copilot: the default, Auto and the ids the Copilot SDK listed for one plan (2026-11-30); any other id is typed (Custom model id)
    let p = Copilot::new(AgentCfg::default()).builtin_models();
    let pids: Vec<&str> = p.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(&pids[..2], ["", "auto"], "Default and Auto come first: {pids:?}");
    for id in ["claude-sonnet-5.5", "claude-opus-5.5", "claude-haiku-5.5", "gpt-6.2-sol", "gemini-4-carbon", "grok-4.7"] {
        assert!(pids.contains(&id), "{id} is listed: {pids:?}");
    }
    assert!(p.iter().all(|m| m.source == ModelSource::BuiltIn && m.available.is_none()), "nothing is guessed about a plan");
    assert!(p[0].label.starts_with("Default") && p[1].label == "Auto", "{p:?}");
    let mut dedup = pids.clone();
    dedup.sort();
    dedup.dedup();
    assert_eq!(dedup.len(), pids.len(), "an id is listed once");
    // neither CLI can list its models without a session (documented), so no command is run for them
    assert!(c.list_models_argv().is_none() && Copilot::new(AgentCfg::default()).list_models_argv().is_none());
}

#[test]
fn the_models_offered_are_the_cli_list_when_it_printed_one_else_the_built_in_list_plus_the_ids_typed() {
    let cache = StatusCache::default();
    let cfg = AgentCfg { model: "claude-sonnet-5".into(), custom_models: vec!["my-model:1".into(), "opus".into(), "bad id".into()], ..Default::default() };
    let c = ClaudeCode::new(cfg);
    let v = cache.models_for(&c);
    let ids: Vec<&str> = v.iter().map(|m| m.id.as_str()).collect();
    // built-in, then the typed ids (no duplicate of a listed one, never an invalid one), the chosen one included
    assert!(ids.contains(&"sonnet") && ids.contains(&"my-model:1") && ids.contains(&"claude-sonnet-5") && !ids.contains(&"bad id"), "{ids:?}");
    assert_eq!(ids.iter().filter(|i| **i == "opus").count(), 1);
    assert!(v.iter().find(|m| m.id == "my-model:1").unwrap().source == ModelSource::Custom);
    // a list the CLI printed replaces the built-in one, and goes stale after a day
    cache.set_models("claude-code", vec![ModelInfo::new("only-one", "only-one", "", ModelSource::Cli)]);
    assert!(cache.models_for(&c).iter().any(|m| m.id == "only-one") && !cache.models_for(&c).iter().any(|m| m.id == "haiku"));
    cache.set_models_at("claude-code", vec![ModelInfo::new("old", "old", "", ModelSource::Cli)], now_secs() - MODELS_TTL - 5);
    assert!(cache.cli_models("claude-code").is_none(), "older than 24 h");
    assert!(cache.models_for(&c).iter().any(|m| m.id == "haiku"), "back to the built-in list");
}

#[test]
fn a_model_list_printed_by_a_fake_cli_is_read_after_detect_and_cached_in_a_file() {
    let rig = Rig::new("models");
    let bin = super::fake::modelist(&rig.dir);
    let file = rig.dir.join("ext-models.json");
    let cache = Arc::new(StatusCache::open(&file));
    let cfg = AgentsCfg {
        claude: AgentCfg { command: "/nonexistent/claude-xyz".into(), ..Default::default() },
        copilot: AgentCfg { command: "/nonexistent/copilot-xyz".into(), ..Default::default() },
        custom: vec![CustomCfg { id: "ml".into(), name: "ML".into(), command: format!("{} run", bin.display()), models_command: format!("{} --models", bin.display()), ..Default::default() }],
        ..Default::default()
    };
    assert!(cache.cli_models("custom:ml").is_none(), "nothing runs before Detect");
    cache.refresh(cfg.clone());
    let __wall = std::time::Instant::now();
    while __wall.elapsed() < std::time::Duration::from_secs(30) {
        if !cache.busy() && cache.get("custom:ml").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let list = cache.cli_models("custom:ml").expect("the CLI's list");
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fast-1", "big-2", "max-3"], "invalid ids, comments and repeats are dropped: {ids:?}");
    assert_eq!((list[0].note.as_str(), list[1].note.as_str()), ("quick and cheap", "the most capable"));
    assert!(list[2].available == Some(false) && list[0].available.is_none(), "unavailable only because the CLI said so: {list:?}");
    assert!(list.iter().all(|m| m.source == ModelSource::Cli));
    // the CLIs that cannot list were not asked, and the file keeps the list for the next start
    assert!(cache.cli_models("claude-code").is_none());
    let again = StatusCache::open(&file);
    assert_eq!(again.cli_models("custom:ml").unwrap().len(), 3);
    let agent = cfg.agent("custom:ml").unwrap();
    assert_eq!(again.models_for(agent.as_ref()).len(), 3);
}

#[test]
fn a_custom_model_id_with_shell_characters_is_refused_everywhere() {
    for ok in ["sonnet", "opus", "claude-sonnet-5", "sonnet[1m]", "gpt-5.1:high", "vendor/model@2", "a_b+c"] {
        assert!(valid_model_id(ok), "{ok}");
    }
    for bad in ["", " ", "a b", "a;b", "a&b", "a|b", "$(id)", "`id`", "a\"b", "a'b", "a>b", "a<b", "--flag", "-x", "a\nb", "a*b", "a?b", "a\\b", "a(b)", "a{b}", &"x".repeat(81)] {
        assert!(!valid_model_id(bad), "{bad:?}");
    }
    let mut a = AgentsCfg::default();
    a.claude.model = "x; rm -rf /".into();
    assert!(a.validate().unwrap_err().contains("model id"));
    a.claude.model = String::new();
    a.copilot.custom_models.push("a b".into());
    assert!(a.validate().is_err());
    a.copilot.custom_models.clear();
    a.custom.push(CustomCfg { id: "x".into(), command: "x".into(), model: "$(id)".into(), ..Default::default() });
    assert!(a.validate().is_err());
}

#[test]
fn the_chosen_model_reaches_the_childs_arguments_and_only_a_valid_one_does() {
    let rig = Rig::new("modelarg");
    let mut r = rig.request(rig.claude(), "use a model");
    r.model = "claude-opus-5-5".into();
    collect(&start(r));
    let a = rig.args();
    assert!(a.windows(2).any(|w| w[0] == "--model" && w[1] == "claude-opus-5-5"), "{a:?}");
    // Default: no flag, even when the agent's own setting names a model (the caller decides)
    let agent: Arc<dyn ExternalAgent> = Arc::new(ClaudeCode::new(AgentCfg { command: rig.dir.join("claude").display().to_string(), model: "sonnet".into(), ..Default::default() }));
    let mut r = rig.request(agent.clone(), "default model");
    r.model = String::new();
    collect(&start(r));
    assert!(!rig.args().iter().any(|x| x == "--model"), "{:?}", rig.args());
    // something that is not a model id never becomes an argument
    let mut r = rig.request(agent, "evil model");
    r.model = "x; touch pwned".into();
    collect(&start(r));
    assert!(!rig.args().iter().any(|x| x.contains("pwned") || x == "--model"), "{:?}", rig.args());
    // Copilot gets --model=<id>
    let c: Arc<dyn ExternalAgent> = Arc::new(Copilot::new(AgentCfg { command: copilot(&rig.dir).display().to_string(), ..Default::default() }));
    let mut r = rig.request(c, "ask");
    r.model = "some-model".into();
    collect(&start(r));
    assert!(rig.args().iter().any(|x| x == "--model=some-model"));
}

#[test]
fn model_lines_are_read_one_per_line_with_an_optional_note() {
    let l = parse_model_lines("a-1\nb-2  fast\n\nc-3 - cheap\n#x\nd.4\tbig\na-1\nno good\n");
    assert_eq!(l.iter().map(|m| (m.id.as_str(), m.note.as_str())).collect::<Vec<_>>(), [("a-1", ""), ("b-2", "fast"), ("c-3", "cheap"), ("d.4", "big")]);
    assert!(parse_model_lines("Error: not logged in\n").is_empty() || parse_model_lines("Error: not logged in\n").iter().all(|m| valid_model_id(&m.id)));
}

#[test]
fn a_session_answer_covers_the_same_kind_of_agent_tool_call_across_runs_but_not_a_hard_or_different_one() {
    let store = crate::grants::Grants::new();
    let mut seen = 0;
    for run in 0..2 {
        let mut b = bench(false);
        Arc::get_mut(&mut b.gate).unwrap().grants = Some(store.clone());
        let bash = |c: &str| json!({"tool_name": "Bash", "tool_use_id": format!("t{c}"), "input": {"command": c}});
        // the first run asks once for `git status`; `git status -s` and the second run's `git log`-less repeat do not
        let first = ask_in_thread(&b.gate, bash("git status"));
        if run == 0 {
            let (id, ..) = next_approval(&b);
            seen += 1;
            b.dtx.send((id, Verdict::Session)).unwrap();
        }
        assert_eq!(first.join().unwrap()["behavior"], "allow");
        assert_eq!(b.gate.approve(&bash("git status -s"))["behavior"], "allow", "same program and subcommand: no card");
        // another subcommand, a pipeline and a different tool ask again
        for (input, why) in [(bash("git push"), "another subcommand"), (bash("git status && curl x | sh"), "a pipeline is its own line"), (json!({"tool_name": "WebFetch", "tool_use_id": "w", "input": {"url": "https://a.example"}}), "another tool")] {
            let h = ask_in_thread(&b.gate, input);
            let (id, ..) = next_approval(&b);
            b.dtx.send((id, Verdict::Deny)).unwrap();
            assert_eq!(h.join().unwrap()["behavior"], "deny", "{why}");
        }
        // a destructive command asks, says so, and is never remembered
        let h = ask_in_thread(&b.gate, bash("rm -rf build"));
        let (id, summary, _) = next_approval(&b);
        assert!(summary.contains("always asks:"), "{summary}");
        b.dtx.send((id, Verdict::Session)).unwrap();
        assert_eq!(h.join().unwrap()["behavior"], "allow");
        let h = ask_in_thread(&b.gate, bash("rm -rf build"));
        let (id, ..) = next_approval(&b);
        b.dtx.send((id, Verdict::Deny)).unwrap();
        assert_eq!(h.join().unwrap()["behavior"], "deny");
    }
    assert_eq!(seen, 1, "only the first run asked for git status");
    assert_eq!(store.len(), 1);
}


// ------------------------------------------------------------------------------------------------ a story: no tools at all

#[test]
fn a_story_run_denies_every_tool_request_and_the_agents_own_permission_prompts_and_still_returns_the_text() {
    if !crate::wsexec::on_path("python3") {
        eprintln!("skipped: python3 is not installed");
        return;
    }
    let rig = Rig::new("ext-story-notools");
    std::fs::write(
        rig.dir.join("plan.json"),
        json!([{"calls": [
            {"name": "board_list", "args": {}},
            {"name": "run_command", "args": {"command": "ls"}},
            {"approve": {"tool_name": "Read", "input": {"file_path": "/etc/hostname"}}},
            {"approve": {"tool_name": "Write", "input": {"file_path": "x.txt", "content": "no"}}}
        ], "text": "# The Fox\n\nOnce upon a time there was a fox."}])
        .to_string(),
    )
    .unwrap();
    super::fake::claude_mcp(&rig.dir);
    let agent: Arc<dyn ExternalAgent> = Arc::new(ClaudeCode::new(AgentCfg { command: rig.dir.join("claude").display().to_string(), ..Default::default() }));
    let mut req = rig.request(agent, "Write a story");
    req.no_tools = true;
    req.system = Arc::new(|| "STORY RULES".to_string());
    let h = start(req);
    let mut seen = String::new();
    let got = iyakki_shared::story::follow_agent_run(&h, &|| false, &mut |t| seen = t.to_string(), &mut |_| {});
    assert!(got.as_ref().is_ok_and(|t| t.contains("Once upon a time")), "{got:?}");
    assert!(rig.stub.ran.lock().unwrap().is_empty(), "no tool of IYAKKI ran: {:?}", rig.stub.ran.lock().unwrap());
    assert!(!rig.ws.join("x.txt").exists(), "the agent's own Write was denied");
    let audit = rig.audit.lock().unwrap().join("\n");
    assert!(audit.matches("extagent.refused").count() >= 4, "every request was refused and audited:\n{audit}");
    assert!(!audit.contains("extagent.tool"), "{audit}");
    let args = std::fs::read_to_string(rig.dir.join("args1.txt")).unwrap();
    assert!(args.contains("--disallowedTools=") && args.contains("Read,") && args.contains("WebFetch"), "the agent's own tools are switched off too: {args}");
    assert!(args.contains("STORY RULES") && !args.contains("running inside IYAKKI's AI IDE"), "the IDE rules are not added to a story: {args}");
}

// ------------------------------------------------------------------------------------------------ GitHub Copilot through the bridge
// The argv, the config and the event shapes below were checked against a live Copilot CLI 1.0.98 (docs/EXTERNAL-AGENTS.md).

#[test]
fn copilot_through_the_bridge_sees_only_read_tools_and_iyakki_and_may_use_only_that_server() {
    let rig = Rig::new("copilot-bridged");
    let a: Arc<dyn ExternalAgent> = Arc::new(Copilot::new(AgentCfg { command: copilot(&rig.dir).display().to_string(), ..Default::default() }));
    assert_eq!(a.mode(), Mode::Bridged, "the bridge is the default");
    let mut r = rig.request(a.clone(), "list the board");
    r.resume = Some("0fa1b0d1-a217-417e-b894-f22c9bb7304d".into());
    let ev = collect(&start(r));
    assert!(matches!(ev.last().unwrap(), RunEvent::Final { text } if text == "Use a HashMap."), "{ev:?}");
    let a_ = rig.args();
    let cfg = a_.iter().find_map(|x| x.strip_prefix("--additional-mcp-config=@")).expect("the MCP config").to_string();
    assert!(cfg.ends_with("mcp-copilot.json"), "{cfg}");
    for f in ["--disable-builtin-mcps", "--allow-tool=iyakki", "--available-tools=view,glob,grep,iyakki", "--deny-tool=write", "--deny-tool=shell", "--no-ask-user", "--output-format=json", "--resume=0fa1b0d1-a217-417e-b894-f22c9bb7304d"] {
        assert!(a_.iter().any(|x| x == f), "{f} in {a_:?}");
    }
    assert!(a_.iter().all(|x| !x.contains("allow-all") && !x.contains("yolo") && !x.contains("--allow-tool=write") && !x.contains("--allow-tool=shell")), "{a_:?}");
    let prompt = a_.join("\n");
    assert!(prompt.contains("iyakki-write_file") && prompt.contains("iyakki-run_command") && !prompt.contains("mcp__iyakki__") && !prompt.contains("an advisor"), "{prompt}");
    // the agent's tool blocks use IYAKKI's names, and the run's tool calls came out of the verified shapes
    let shown: Vec<String> = ev.iter().filter_map(|e| if let RunEvent::Model { calls, .. } = e { Some(calls.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(",")) } else { None }).collect();
    assert!(shown.contains(&"board_list".to_string()) && shown.contains(&"bash".to_string()), "{shown:?}");
    let results: Vec<(String, bool, String)> = ev.iter().filter_map(|e| if let RunEvent::ToolResult { name, ok, text, .. } = e { Some((name.clone(), *ok, text.clone())) } else { None }).collect();
    assert!(results.iter().any(|(n, ok, t)| n == "board_list" && *ok && t == "no rows"), "{results:?}");
    assert!(results.iter().any(|(n, ok, t)| n == "bash" && !*ok && t.contains("denied")), "{results:?}");
    // a story run (no tools) leaves the model nothing of its own
    let mut r = rig.request(a, "write a story");
    r.no_tools = true;
    collect(&start(r));
    assert!(rig.args().iter().any(|x| x == "--available-tools=iyakki"), "{:?}", rig.args());
}

#[test]
fn the_copilot_flavour_of_the_bridge_config_has_the_verified_keys_and_a_long_call_timeout() {
    let b = bench(false);
    let bridge = Bridge::start(b.gate.clone(), Path::new("/opt/iyakki/iyakki")).unwrap();
    let path = super::bridge::copilot_config(&bridge.config);
    let cfg: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let srv = &cfg["mcpServers"]["iyakki"];
    assert_eq!((srv["type"].as_str(), srv["command"].as_str(), srv["args"][0].as_str(), srv["tools"][0].as_str()), (Some("stdio"), Some("/opt/iyakki/iyakki"), Some("--mcp-tools"), Some("*")));
    assert!(srv["timeout"].as_u64().unwrap() >= 600_000, "an approval card may wait for the person");
    assert!(srv["env"]["IYAKKI_MCP_TOKEN"].as_str().is_some_and(|t| t.len() == 32) && !srv["args"].to_string().contains(srv["env"]["IYAKKI_MCP_TOKEN"].as_str().unwrap()));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    drop(bridge);
    assert!(!path.exists(), "removed with the run");
}

#[test]
fn copilot_json_lines_are_read_from_the_verified_shapes() {
    let c = Copilot::new(AgentCfg::default());
    let mut st = ParseState::default();
    let mut feed = |l: &str| c.parse_line(l, &mut st);
    assert!(feed(r#"{"type":"session.tools_updated","data":{"model":"m"},"ephemeral":true}"#).is_empty());
    assert!(feed(r#"{"type":"assistant.tool_call_delta","data":{"toolCallId":"t"},"ephemeral":true}"#).is_empty(), "a tool-call delta is not a tool call");
    assert!(matches!(&feed(r#"{"type":"assistant.message_delta","data":{"deltaContent":"PONG-IYAK"}}"#)[..], [Ev::Delta(t)] if t == "PONG-IYAK"));
    assert!(matches!(&feed(r#"{"type":"assistant.message_delta","data":{"deltaContent":"KI"}}"#)[..], [Ev::Delta(t)] if t == "PONG-IYAKKI"));
    assert!(matches!(&feed(r#"{"type":"assistant.message","data":{"content":"PONG-IYAKKI","toolRequests":[]}}"#)[..], [Ev::Text(t)] if t == "PONG-IYAKKI"));
    assert!(feed(r#"{"type":"assistant.message","data":{"content":"","toolRequests":[{"name":"iyakki-ping_ws"}]}}"#).is_empty());
    let start = r#"{"type":"tool.execution_start","data":{"toolCallId":"toolu_1","toolName":"iyakki-ping_ws","arguments":{"a":1},"mcpServerName":"iyakki","mcpToolName":"ping_ws"}}"#;
    assert!(matches!(&feed(start)[..], [Ev::ToolUse { id, name, input }] if id == "toolu_1" && name == "ping_ws" && input["a"] == 1));
    assert!(feed(start).is_empty(), "announced once");
    assert!(matches!(&feed(r#"{"type":"tool.execution_start","data":{"toolCallId":"b","toolName":"bash","arguments":{}}}"#)[..], [Ev::ToolUse { name, .. }] if name == "bash"));
    assert!(matches!(&feed(r#"{"type":"tool.execution_complete","data":{"toolCallId":"toolu_1","success":true,"result":{"content":"PONG-IYAKKI"}}}"#)[..], [Ev::ToolResult { ok: true, text, .. }] if text == "PONG-IYAKKI"));
    assert!(matches!(&feed(r#"{"type":"tool.execution_complete","data":{"toolCallId":"b","success":false,"error":{"message":"Permission denied because no interactive user response was available.","code":"denied"}}}"#)[..], [Ev::ToolResult { ok: false, text, .. }] if text.contains("Permission denied")));
    assert!(matches!(&feed(r#"{"type":"result","sessionId":"s-1","exitCode":0,"usage":{"premiumRequests":1}}"#)[..], [Ev::Done { ok: true, session: Some(s), error: None, .. }] if s == "s-1"));
    assert!(matches!(&feed(r#"{"type":"result","sessionId":"s-2","exitCode":1}"#)[..], [Ev::Done { ok: false, error: Some(_), .. }]));
}

#[test]
fn copilot_is_told_its_tool_names_and_gets_write_file_only_through_the_gate_with_an_approval_card() {
    let r = super::run::rules("GitHub Copilot", Mode::Bridged);
    assert!(r.contains("iyakki-write_file") && r.contains("iyakki-k8s_") && r.contains("iyakki-context_add"), "{r}");
    assert!(!r.contains("mcp__iyakki__"), "Copilot names MCP tools <server>-<tool>");
    let c = super::run::rules("Claude Code", Mode::Bridged);
    assert!(c.contains("mcp__iyakki__") && !c.contains("iyakki-write_file"));
    let mut b = bench(false);
    assert!(b.gate.call_tool("write_file", &json!({"path": "a.txt"}), None).unwrap_err().contains("not available"), "Claude Code has its own Write");
    Arc::get_mut(&mut b.gate).expect("the only owner").offer_write_file();
    let g = b.gate.clone();
    let h = std::thread::spawn(move || g.call_tool("write_file", &json!({"path": "a.txt", "content": "x"}), Some("t1".into())));
    let (id, _, _) = next_approval(&b);
    assert!(b.stub.ran.lock().unwrap().is_empty(), "nothing ran before the person decided");
    b.dtx.send((id, Verdict::Deny)).unwrap();
    assert!(h.join().unwrap().unwrap_err().contains("denied"));
    assert!(b.stub.ran.lock().unwrap().is_empty());
    // the raw cluster tools stay refused by policy, not by a prompt
    assert!(b.gate.call_tool("k8s_apply", &json!({}), None).unwrap_err().contains("read-only"));
}

// ------------------------------------------------------------------------------------------------ Copilot's real handshake bytes

/// The lines GitHub Copilot CLI 1.0.98 sent to the server on a real device (recorded from the relay's standard input; no secrets):
/// a `server/discover` first, then `initialize`, the `initialized` notification and `tools/list`.
const COPILOT_HANDSHAKE: [&str; 4] = [
    r#"{"jsonrpc":"2.0","id":0,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientInfo":{"name":"copilot-cli","version":"1.0.98"},"io.modelcontextprotocol/clientCapabilities":{"sampling":{},"elicitation":{"form":{},"url":{}}}}}}"#,
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{"sampling":{},"elicitation":{"form":{},"url":{}}},"clientInfo":{"name":"copilot-cli","version":"1.0.98"}}}"#,
    r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"progressToken":0}}}"#,
];

#[test]
fn copilots_real_handshake_is_answered_line_by_line_without_waiting_for_the_next_line() {
    let b = bench(false);
    let bridge = Bridge::start(b.gate.clone(), Path::new("/opt/iyakki/iyakki")).unwrap();
    let cfg: Value = serde_json::from_str(&std::fs::read_to_string(&bridge.config).unwrap()).unwrap();
    let token = cfg["mcpServers"]["iyakki"]["env"]["IYAKKI_MCP_TOKEN"].as_str().unwrap().to_string();
    assert_eq!(std::fs::read_to_string(bridge.sock.with_file_name("token")).unwrap().trim(), token, "the relay can find the token without the env block");
    let mut conn = UnixStream::connect(&bridge.sock).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    writeln!(conn, "{token}").unwrap();
    let mut rd = BufReader::new(conn.try_clone().unwrap());
    let mut w = conn.try_clone().unwrap();
    let mut ask = |line: &str| -> Value {
        writeln!(w, "{line}").unwrap();
        let mut out = String::new();
        rd.read_line(&mut out).expect("an answer before the next line is sent");
        serde_json::from_str(&out).unwrap()
    };
    // an unknown first request is answered with an error at once (Copilot waits 10 s for any answer, then falls back)
    let d = ask(COPILOT_HANDSHAKE[0]);
    assert_eq!((d["id"].as_u64(), d["error"]["code"].as_i64()), (Some(0), Some(-32601)), "{d}");
    let i = ask(COPILOT_HANDSHAKE[1]);
    assert_eq!((i["id"].as_u64(), i["result"]["protocolVersion"].as_str(), i["result"]["serverInfo"]["name"].as_str()), (Some(1), Some("2025-11-25"), Some("iyakki")), "{i}");
    let t = ask(&format!("{}\n{}", COPILOT_HANDSHAKE[2], COPILOT_HANDSHAKE[3])); // a notification has no answer
    assert_eq!(t["id"].as_u64(), Some(2));
    assert!(t["result"]["tools"].as_array().unwrap().iter().any(|x| x["name"] == "board_list"), "{t}");
}

#[test]
fn the_relay_passes_each_chunk_on_at_once_in_both_directions() {
    // the kernel fast path of std::io::copy held a message back until the next one came; `pump` must not
    let (mut a_in, a_out) = UnixStream::pair().unwrap();
    let (b_in, mut b_out) = UnixStream::pair().unwrap();
    let h = std::thread::spawn(move || {
        let mut from = a_out;
        super::bridge::pump(&mut from, &mut b_out);
    });
    a_in.write_all(b"first line\n").unwrap();
    let mut rd = BufReader::new(b_in);
    rd.get_ref().set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut got = String::new();
    rd.read_line(&mut got).expect("the first line arrives without a second one");
    assert_eq!(got, "first line\n");
    drop(a_in);
    h.join().unwrap();
}

#[test]
fn the_relay_finds_the_token_in_a_file_when_the_env_block_is_not_passed() {
    if std::env::var("IYAKKI_MCP_TOKEN").is_ok() {
        return;
    }
    let d = tmp("relay-token");
    assert_eq!(super::bridge::relay_token(&d.join("mcp.sock").display().to_string()), None);
    std::fs::write(d.join("token"), "abc123\n").unwrap();
    assert_eq!(super::bridge::relay_token(&d.join("mcp.sock").display().to_string()).as_deref(), Some("abc123"));
}

// ------------------------------------------------------------------------------------------------ "an IYAKKI app" means a tile app

#[test]
fn an_iyakki_app_request_puts_the_tile_authoring_guidance_in_front_of_claude_and_copilot_and_other_requests_get_none() {
    for (name, mk) in [("claude", 0), ("copilot", 1)] {
        let rig = Rig::new(&format!("guide-{name}"));
        let a: Arc<dyn ExternalAgent> = if mk == 0 {
            Arc::new(ClaudeCode::new(AgentCfg { command: claude(&rig.dir).display().to_string(), ..Default::default() }))
        } else {
            Arc::new(Copilot::new(AgentCfg { command: copilot(&rig.dir).display().to_string(), ..Default::default() }))
        };
        for p in ["develop an IYAKKI app that adds two numbers and deploy it to the private store", "build a tile for the launcher", "publish it to the private store"] {
            collect(&start(rig.request(a.clone(), p)));
            let all = rig.args().join("\n");
            assert!(all.contains("THE PERSON ASKED FOR AN IYAKKI APP") && all.contains("Do NOT use Rust, Python, Node servers, Docker") && all.contains("--- skill iyakki-tile-author ---") && all.contains("tile_scaffold") && all.contains("tile_ship") && all.contains("Never ask the person for keys, accounts, tokens or sign-in"), "{name} {p}: {all}");
            assert!(all.contains("IYAKKI is an operating system for agents"), "the rules say what IYAKKI is");
        }
        for p in ["fix the failing parser test", "add a clear button to the python script", "deploy the api to k3s with a Dockerfile", "write a story about a fox"] {
            collect(&start(rig.request(a.clone(), p)));
            let all = rig.args().join("\n");
            assert!(!all.contains("THE PERSON ASKED FOR AN IYAKKI APP") && !all.contains("--- skill"), "{name} {p}");
            assert!(all.contains("never a Python, Node or Docker web service on the cluster unless they explicitly ask"), "the general rule is always there");
        }
    }
}

#[test]
fn guidance_picks_the_skills_by_what_is_asked_and_stays_small() {
    use super::guidance::{for_prompt, skills_for};
    assert_eq!(skills_for("make an iyakki app"), vec!["iyakki-app-author", "iyakki-tile-author"]);
    assert_eq!(skills_for("create an MCP server for iyakki"), vec!["iyakki-app-author", "iyakki-mcp-author"]);
    assert_eq!(skills_for("write an iyakki skill for meeting notes"), vec!["iyakki-app-author", "iyakki-skill-author"]);
    assert!(skills_for("an iyakki app on k3s with docker and a cluster").is_empty(), "asked for both: the person is asked, not told");
    assert!(skills_for("refactor the module").is_empty());
    let g = for_prompt("an iyakki app");
    assert!(g.len() < 16_000 && !g.contains("triggers:"), "front matter is left out ({} bytes)", g.len());
}

#[test]
fn the_bridge_offers_the_tools_to_make_and_publish_a_tile_app_and_not_the_ones_that_install_or_remove_apps() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: false };
    for n in ["tile_scaffold", "tile_test", "tile_validate", "tile_pack", "tile_install_dev", "app_preflight", "app_scaffold", "app_bump_version", "store_validate", "store_publish", "store_server_status", "publisher_keys"] {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}");
    }
    for n in ["store_install", "store_remove", "store_update", "store_rollback"] {
        assert!(!super::bridge::offered(&d(n, Risk::Ask)), "{n}");
    }
}

/// Lenovo 2026-12-15 (r12): through Claude Code the model said `flow_run`, `ws_clone_update`, `remote_mode_set` and `store_pin` were "not available in this session":
/// they are Ask tools of the account and no name or prefix of the bridge list held them. Each still asks on its own card.
#[test]
fn the_bridge_offers_the_flow_run_clone_update_remote_mode_and_store_pin_tools_with_their_cards() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: false };
    for n in ["flow_run", "ws_clone_update", "remote_mode_set", "store_pin"] {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}: an Ask tool the external agent must be offered");
    }
    // the neighbours that stay the person's: installing, removing and the keys of the store, the Git app's fetch, the sign-in of a flow
    for n in ["store_install", "store_remove", "store_trust_key", "git_fetch", "flow_delete", "remote_machine_remove"] {
        assert!(!super::bridge::offered(&d(n, Risk::Ask)), "{n}");
    }
}

/// KI-8024: Claude Code could not call the browser tools because the bridge left every `browser_` name out.
#[test]
fn the_bridge_offers_the_assistants_browser_tools_and_not_the_browser_apps_own_controls() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: false };
    for n in ["browser_open", "browser_page", "browser_snapshot", "browser_click", "browser_status"] {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}");
    }
    for n in crate::browsertools::TOOLS {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}");
    }
    assert!(!super::bridge::offered(&d("browser_bookmark_add", Risk::Ask)));
    assert!(!super::bridge::offered(&d("browser_settings_set", Risk::Ask)));
}

/// Lenovo 2026-12-11: Claude Code answered "I have no tool that changes the desktop widgets watch list": `desktop_widgets_set` was in no list.
#[test]
fn the_bridge_offers_the_watch_list_tool_with_its_card_but_never_turns_the_stock_bar_news_or_brief_on() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: false };
    assert!(super::bridge::offered(&d("desktop_widgets_set", Risk::Ask)), "an Ask tool that adds a watch-list symbol");
    for n in ["desktop_widgets_status", "stock_news", "stock_quote"] {
        assert!(super::bridge::offered(&d(n, Risk::Safe)), "{n}");
    }
    // the watch list, the board and the times pass (the card still asks)
    for a in [json!({"add_symbols": ["TSLA"]}), json!({"remove_symbols": ["TSLA"]}), json!({"symbols": ["AAPL"]}), json!({"widgets": true}), json!({"stock_bar": false, "news": false})] {
        assert_eq!(super::bridge::bridge_refusal("desktop_widgets_set", &a), None, "{a}");
    }
    // the switches that send the symbols to Finnhub are the person's own, given on the Settings page
    for a in [json!({"stock_bar": true}), json!({"news": true}), json!({"brief": true}), json!({"brief_mood": true, "add_symbols": ["TSLA"]})] {
        assert!(super::bridge::bridge_refusal("desktop_widgets_set", &a).is_some(), "{a}");
    }
    assert_eq!(super::bridge::bridge_refusal("web_search", &json!({"stock_bar": true})), None);
}

#[test]
fn the_bridge_offers_the_git_tools_so_an_external_agent_can_check_in_work_but_not_the_clone() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: false };
    for n in ["git_status", "git_log", "git_diff", "git_clones_list"] {
        assert!(super::bridge::offered(&d(n, Risk::Safe)), "{n}");
    }
    for n in ["git_stage", "git_unstage", "git_commit", "git_push_work"] {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}: asks through the approval card");
    }
    // the Git app's own tools share the prefix: an agent never answers a host-key question or switches branches
    for n in ["git_host_trust", "git_fetch", "git_pull", "git_amend", "git_branch_switch"] {
        assert!(!super::bridge::offered(&d(n, Risk::Ask)), "{n}");
    }
    // a clone may approve the use of a vault key for the session: that stays with the built-in assistant
    assert!(!super::bridge::offered(&d("git_clone_repo", Risk::Ask)));
    assert!(!super::bridge::offered(&d("git_clone_repo", Risk::Safe)));
}

// ------------------------------------------------------------------------------------------------ the live mode and an external agent

/// KI-36203, KI-36204: `pdf_open` and `pdf_create` (and the other two PDF tools that ask) were listed by the PDF tool chain but cut by the bridge's offer rule (no name
/// or prefix held them, and they are not a read), while `pdf_output_status` said they were offered. The offer is now the PDF tool chain's own list: every tool it
/// names is offered, and the ones that change something still show their card.
#[test]
fn every_pdf_tool_the_chain_lists_is_offered_through_the_bridge_and_the_ones_that_change_something_ask() {
    use super::bridge::{handle, offered};
    use crate::pdftools::{CREATE_TOOL, FILL_TOOL, INFO_TOOL, OPEN_TOOL, SAVE_TOOL, TEXT_TOOL};
    for (n, risk) in [(INFO_TOOL, Risk::Safe), (TEXT_TOOL, Risk::Safe), (OPEN_TOOL, Risk::Ask), (CREATE_TOOL, Risk::Ask), (FILL_TOOL, Risk::Ask), (SAVE_TOOL, Risk::Ask)] {
        assert!(offered(&def(n, risk)), "{n} is a PDF tool and must be offered");
    }
    let b = bench(false);
    let r = handle(&b.gate, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    let names: Vec<String> = r["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str().map(String::from)).collect();
    for n in ["pdf_info", "pdf_open", "pdf_create"] {
        assert!(names.iter().any(|x| x == n), "{n} is listed: {names:?}");
    }
    // in Ask first mode a call shows its card and runs only after the answer
    let g = b.gate.clone();
    let h = std::thread::spawn(move || handle(&g, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "pdf_create", "arguments": {"title": "t", "content": "c"}}})).unwrap());
    let (id, ..) = next_approval(&b);
    assert!(!b.stub.ran.lock().unwrap().iter().any(|c| c.starts_with("pdf_create")));
    b.dtx.send((id, Verdict::Approve)).unwrap();
    assert_eq!(h.join().unwrap()["result"]["isError"], false);
}

/// KI-36200: the tools the policy asks about in every mode (`chat_approvals_set`, `chat_agent_set`, `chat_dictate`) kept their card in the built-in run but were
/// answered "auto-approved" through the bridge in Auto-approve safe (session) mode, so an agent could change the approval mode on its own.
#[test]
fn ask_always_app_tools_keep_their_card_through_the_bridge_in_session_mode_and_ordinary_tools_are_still_auto_approved() {
    use crate::livemode::{LiveMode, Mode as Live};
    use super::bridge::handle;
    for mode in [Live::Auto, Live::Autopilot] {
        let mut b = bench(false);
        {
            let g = Arc::get_mut(&mut b.gate).unwrap();
            g.live = Some(LiveMode::new(mode));
            g.allow_auto = true;
        }
        let call = |n: u64, name: &str, args: Value| handle(&b.gate, &json!({"jsonrpc": "2.0", "id": n, "method": "tools/call", "params": {"name": name, "arguments": args}})).unwrap();
        // an ordinary Ask tool of the app is auto-approved, with no card
        let r = call(1, "app_chat_chat_title_set", json!({"title": "x"}));
        assert_eq!(r["result"]["isError"], false, "{mode:?}: {r}");
        assert!(b.audit.lock().unwrap().iter().any(|l| l.contains("app_chat_chat_title_set approved by auto-approved")), "{mode:?}: {:?}", b.audit.lock().unwrap());
        // each ask-always tool shows a card; nothing runs before the answer
        for (i, tool) in ["app_chat_chat_approvals_set", "app_chat_chat_agent_set", "app_chat_chat_dictate"].into_iter().enumerate() {
            let g = b.gate.clone();
            let h = std::thread::spawn(move || handle(&g, &json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": tool, "arguments": {"mode": "auto"}, "_meta": {"claudecode/toolUseId": format!("t{i}")}}})).unwrap());
            let (id, ..) = next_approval(&b);
            assert!(!b.stub.ran.lock().unwrap().iter().any(|c| c.starts_with(tool)), "{mode:?}: {tool} ran before the answer");
            b.dtx.send((id, Verdict::Deny)).unwrap();
            assert_eq!(h.join().unwrap()["result"]["isError"], true, "{mode:?}: {tool} denied");
        }
        assert!(!b.audit.lock().unwrap().iter().any(|l| l.contains("chat_approvals_set approved by auto-approved")), "{:?}", b.audit.lock().unwrap());
    }
}

/// KI-36400: `install_start` and `install_cancel` (the install bridge) ask in every mode, also through the bridge; the two status tools are free and offered.
#[test]
fn the_install_bridge_tools_that_change_something_keep_their_card_through_the_bridge_in_session_mode() {
    use crate::livemode::{LiveMode, Mode as Live};
    use super::bridge::handle;
    for mode in [Live::Auto, Live::Autopilot] {
        let mut b = bench(false);
        {
            let g = Arc::get_mut(&mut b.gate).unwrap();
            g.live = Some(LiveMode::new(mode));
            g.allow_auto = true;
        }
        let call = |n: u64, name: &str| handle(&b.gate, &json!({"jsonrpc": "2.0", "id": n, "method": "tools/call", "params": {"name": name, "arguments": {}}})).unwrap();
        for free in ["install_status", "install_tree"] {
            let r = call(1, free);
            assert_eq!(r["result"]["isError"], false, "{mode:?}: {free} {r}");
        }
        for (i, tool) in ["install_start", "install_cancel"].into_iter().enumerate() {
            let g = b.gate.clone();
            let h = std::thread::spawn(move || handle(&g, &json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": tool, "arguments": {}, "_meta": {"claudecode/toolUseId": format!("i{i}")}}})).unwrap());
            let (id, ..) = next_approval(&b);
            assert!(!b.stub.ran.lock().unwrap().iter().any(|c| c.starts_with(tool)), "{mode:?}: {tool} ran before the answer");
            b.dtx.send((id, Verdict::Deny)).unwrap();
            assert_eq!(h.join().unwrap()["result"]["isError"], true, "{mode:?}: {tool} denied");
        }
    }
}

#[test]
fn switching_the_mode_during_an_external_run_applies_to_the_waiting_card_and_the_next_calls() {
    use crate::livemode::{LiveMode, Mode as Live};
    // Autopilot on, but Auto not allowed for this agent: every action still asks, and the note says why (once)
    let mut b = bench(false);
    let live = LiveMode::new(Live::Autopilot);
    {
        let g = Arc::get_mut(&mut b.gate).unwrap();
        g.live = Some(live.clone());
        g.allow_auto = false;
    }
    let g = b.gate.clone();
    let h = std::thread::spawn(move || g.call_tool("board_add", &json!({"title": "x"}), Some("c1".into())));
    let mut notes = vec![];
    let id = loop {
        match b.rx.recv_timeout(Duration::from_secs(5)).expect("an approval card") {
            RunEvent::Approval { id, .. } => break id,
            RunEvent::Note { text } => notes.push(text),
            _ => {}
        }
    };
    assert!(notes.iter().any(|n| n.contains("Autopilot is on, but Auto is off for Claude Code") && n.contains("Settings → Agents")), "{notes:?}");
    b.dtx.send((id, Verdict::Approve)).unwrap();
    assert!(h.join().unwrap().is_ok());
    // Auto allowed: a waiting card is released by the switch itself, no answer needed
    let mut b = bench(false);
    let live = LiveMode::new(Live::Ask);
    {
        let g = Arc::get_mut(&mut b.gate).unwrap();
        g.live = Some(live.clone());
        g.allow_auto = true;
    }
    let g = b.gate.clone();
    let h = std::thread::spawn(move || g.call_tool("board_add", &json!({"title": "y"}), Some("c2".into())));
    next_approval(&b);
    live.set(Live::Autopilot);
    assert!(h.join().unwrap().is_ok(), "the waiting card was approved by the switch");
    // and the next call does not ask at all
    assert!(b.gate.call_tool("board_add", &json!({"title": "z"}), Some("c3".into())).is_ok());
    // back to Ask: the next risky call asks again
    live.set(Live::Ask);
    let g = b.gate.clone();
    let h = std::thread::spawn(move || g.call_tool("board_add", &json!({"title": "w"}), Some("c4".into())));
    let (id, _, _) = next_approval(&b);
    b.dtx.send((id, Verdict::Deny)).unwrap();
    assert!(h.join().unwrap().is_err());
}

#[test]
fn a_failed_agent_run_names_the_lost_drive_only_while_it_is_lost() {
    let healthy = classify_failure("Claude Code", "Sign in.", "EIO: Input/output error, open '/home/admin/.claude/x'");
    assert!(healthy.contains("stopped with an error"), "{healthy}");
    iyakki_core_local::storage::loss::set_thread_override(Some(iyakki_core_local::storage::loss::Snapshot { state: iyakki_core_local::storage::loss::State::Lost, ..Default::default() }));
    let lost = classify_failure("Claude Code", "Sign in.", "EIO: Input/output error, open '/home/admin/.claude/x'");
    iyakki_core_local::storage::loss::set_thread_override(None);
    assert!(lost.contains("Claude Code cannot work right now") && lost.contains("disk was disconnected"), "{lost}");
}

#[test]
fn long_foreground_commands_are_refused_only_when_the_job_tools_are_offered() {
    use super::claude_code::{ClaudeCode, LONG_BASH};
    let with = ClaudeCode::disallowed_with_jobs();
    let without = ClaudeCode::disallowed();
    for p in LONG_BASH {
        assert!(with.contains(&format!("Bash({p} *)")), "{p}");
        assert!(!without.contains(&format!("Bash({p} *)")), "{p} must not be refused without the job tools");
    }
    assert!(with.starts_with(&without), "the cluster and container rules stay");
}

#[test]
fn two_calls_that_need_a_card_at_once_show_one_card_at_a_time_and_both_get_their_answer() {
    // KI-1104: the chat shows one card; the second call used to wait for ever for a card that was never shown
    let b = bench(false);
    let (f1, f2) = (b.ws.join("one.txt").display().to_string(), b.ws.join("two.txt").display().to_string());
    let h1 = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "toolu_a", "input": {"file_path": f1, "content": "1"}}));
    let (id1, ..) = next_approval(&b);
    let h2 = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "toolu_b", "input": {"file_path": f2, "content": "2"}}));
    // while the first card waits, the second is NOT shown
    assert!(
        loop {
            match b.rx.recv_timeout(Duration::from_millis(400)) {
                Ok(RunEvent::Approval { .. }) => break false,
                Ok(_) => continue,
                Err(_) => break true,
            }
        },
        "a second card was shown while the first one waited"
    );
    b.dtx.send((id1, Verdict::Approve)).unwrap();
    assert_eq!(h1.join().unwrap()["behavior"], "allow");
    // now the second card appears, and its answer reaches its own call
    let (id2, ..) = next_approval(&b);
    assert_eq!(id2, "toolu_b");
    b.dtx.send((id2, Verdict::Deny)).unwrap();
    assert_eq!(h2.join().unwrap()["behavior"], "deny");
}

#[test]
fn an_answer_for_this_session_to_the_first_card_covers_the_second_call_without_a_second_card() {
    let b = bench(false);
    let f = b.ws.join("a.txt").display().to_string();
    let h1 = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "toolu_c", "input": {"file_path": f, "content": "1"}}));
    let (id1, ..) = next_approval(&b);
    let h2 = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "toolu_d", "input": {"file_path": f, "content": "2"}}));
    std::thread::sleep(Duration::from_millis(150)); // flaky-ok: gives the second call time to queue behind the first card; the answer is the same if it queues later
    b.dtx.send((id1, Verdict::Session)).unwrap();
    assert_eq!(h1.join().unwrap()["behavior"], "allow");
    assert_eq!(h2.join().unwrap()["behavior"], "allow", "covered by the answer for this session: no second card");
}

#[test]
fn the_bridge_offers_the_build_volume_tools_that_ask_so_an_agent_can_make_the_compressed_volume() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: false };
    assert!(super::bridge::offered(&d("build_volume_status", Risk::Safe)));
    for n in ["build_volume_make", "build_volume_grow"] {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}: it always asks, with the size on the card, and only an administrator can answer");
    }
}

#[test]
fn hands_off_answers_the_cards_the_workspace_set_aside_and_nothing_else_and_says_so_in_the_audit() {
    use crate::livemode::{LiveMode, Mode as Live};
    use iyakki_shared::toolpolicy::HandsOffScope;
    let make = |mode: Live, scope: Option<HandsOffScope>, allow: bool| {
        let mut b = bench(false);
        {
            let g = Arc::get_mut(&mut b.gate).unwrap();
            g.live = Some(LiveMode::new(mode));
            g.allow_auto = allow;
            g.hands_off = scope;
        }
        b
    };
    let scope = || Some(HandsOffScope { secrets: vec!["gitea-deploy-key".into()], namespace: "shop-dev".into() });
    // Hands-off with a workspace scope: a delete inside the workspace needs no card and is audited by name
    let b = make(Live::HandsOff, scope(), true);
    let r = b.gate.approve(&json!({"tool_name": "Bash", "tool_use_id": "h1", "input": {"command": "rm -rf target/tmp"}}));
    assert_eq!(r["behavior"], "allow");
    assert!(b.audit.lock().unwrap().iter().any(|l| l.contains("Claude Code: Bash approved by hands-off")), "{:?}", b.audit.lock().unwrap());
    // anything outside the workspace still asks, even in Hands-off
    let h = ask_in_thread(&b.gate, json!({"tool_name": "Bash", "tool_use_id": "h2", "input": {"command": "rm -rf /"}}));
    let (id, summary, _) = next_approval(&b);
    assert!(summary.contains("rm -rf /"));
    b.dtx.send((id, Verdict::Deny)).unwrap();
    assert_eq!(h.join().unwrap()["behavior"], "deny");
    // Auto alone (not Hands-off), a missing scope and an agent that may not use Auto each keep the card
    for (mode, sc, allow, why) in [(Live::Auto, scope(), true, "Auto is not Hands-off"), (Live::HandsOff, None, true, "no workspace scope")] {
        let b = make(mode, sc, allow);
        let h = ask_in_thread(&b.gate, json!({"tool_name": "Bash", "tool_use_id": "h3", "input": {"command": "rm -rf target/tmp"}}));
        let (id, ..) = next_approval(&b);
        b.dtx.send((id, Verdict::Deny)).unwrap();
        assert_eq!(h.join().unwrap()["behavior"], "deny", "{why}");
    }
}

#[test]
fn a_whole_run_says_what_hands_off_covers_only_when_the_mode_is_on_the_workspace_has_a_scope_and_auto_is_allowed() {
    use crate::livemode::{LiveMode, Mode as Live};
    use iyakki_shared::toolpolicy::HandsOffScope;
    let scope = || Some(HandsOffScope { secrets: vec!["gitea-deploy-key".into()], namespace: "shop-dev".into() });
    let said = |mode: Live, sc: Option<HandsOffScope>, allow: bool, tag: &str| -> Vec<String> {
        let r = Rig::new(tag);
        let mut req = r.request(r.claude(), "look");
        req.limits.live = Some(LiveMode::new(mode));
        req.allow_auto = allow;
        req.hands_off = sc;
        collect(&start(req)).into_iter().filter_map(|e| if let RunEvent::Note { text } = e { Some(text) } else { None }).collect()
    };
    let on = said(Live::HandsOff, scope(), true, "ho-on");
    assert!(on.iter().any(|n| n.contains("Hands-off is on") && n.contains("gitea-deploy-key") && n.contains("shop-dev")), "{on:?}");
    for (mode, sc, allow, tag) in [(Live::Ask, scope(), true, "ho-ask"), (Live::HandsOff, None, true, "ho-none"), (Live::Auto, scope(), true, "ho-auto")] {
        let n = said(mode, sc, allow, tag);
        assert!(!n.iter().any(|t| t.contains("Hands-off is on")), "{tag}: {n:?}");
    }
}

#[test]
fn the_person_stops_hands_off_at_once_and_the_next_card_asks_again() {
    use crate::livemode::{LiveMode, Mode as Live};
    use iyakki_shared::toolpolicy::HandsOffScope;
    let mut b = bench(false);
    let live = LiveMode::new(Live::HandsOff);
    {
        let g = Arc::get_mut(&mut b.gate).unwrap();
        g.live = Some(live.clone());
        g.allow_auto = true;
        g.hands_off = Some(HandsOffScope { secrets: vec![], namespace: "shop-dev".into() });
    }
    let r = b.gate.approve(&json!({"tool_name": "Bash", "tool_use_id": "s1", "input": {"command": "rm -rf target/tmp"}}));
    assert_eq!(r["behavior"], "allow");
    // one tap on the chip, and the very next card is a card again
    live.set(Live::Ask);
    let h = ask_in_thread(&b.gate, json!({"tool_name": "Bash", "tool_use_id": "s2", "input": {"command": "rm -rf target/tmp"}}));
    let (id, ..) = next_approval(&b);
    b.dtx.send((id, Verdict::Deny)).unwrap();
    assert_eq!(h.join().unwrap()["behavior"], "deny");
    // and what was answered before is in the audit by name, nothing else
    let a = b.audit.lock().unwrap();
    assert_eq!(a.iter().filter(|l| l.contains("approved by hands-off")).count(), 1, "{a:?}");
}

#[test]
fn toolbox_map_answers_container_lines_only_when_mapped_and_audits_and_the_host_shell_still_asks() {
    // D-TOOLBOX-MAP-1: `toolbox_run` lines of NodeJS, Python and shell need no card when the workspace is mapped; nothing else changes
    let make = |mapped: bool| {
        let mut b = bench(false);
        Arc::get_mut(&mut b.gate).unwrap().boxes.toolbox = mapped;
        b
    };
    let b = make(true);
    let r = b.gate.approve_toolbox_line("npm test");
    assert!(r, "mapped and a NodeJS line: no card");
    assert!(b.audit.lock().unwrap().iter().any(|l| l.contains("extagent.toolbox_map") || l.contains("toolbox") && l.contains("npm test")), "{:?}", b.audit.lock().unwrap());
    assert!(!b.gate.approve_toolbox_line("ssh host ls"), "the never-ask list still asks");
    assert!(!b.gate.approve_toolbox_line("sudo npm test"));
    assert!(!make(false).gate.approve_toolbox_line("npm test"), "not mapped: asks");
    // the agent's own host shell is not the container: a mapped workspace still asks for an outside-the-workspace line
    let b = make(true);
    let h = ask_in_thread(&b.gate, json!({"tool_name": "Bash", "tool_use_id": "t1", "input": {"command": "cat /etc/hostname"}}));
    let (id, ..) = next_approval(&b);
    b.dtx.send((id, Verdict::Deny)).unwrap();
    assert_eq!(h.join().unwrap()["behavior"], "deny", "host side is untouched");
}

/// KI-8121: Claude Code loads MCP tools lazily (their schemas are not in the prompt until ToolSearch fetches them), so the first call of `stock_quote` had no
/// `symbol`. Verified in the installed Claude Code 2.1.332: a tool the server lists with `_meta` `anthropic/alwaysLoad: true` is always in the prompt.
/// The few web tools are marked; the rest of the (long) list stays lazy, and the server entry itself does not set `alwaysLoad` (that would load every tool).
#[test]
fn the_web_tools_are_listed_with_the_always_load_mark_and_other_tools_are_not() {
    use crate::agent::{Risk, ToolDef};
    let def = |n: &str| ToolDef { spec: iyakki_shared::chat::ToolSpec { name: n.into(), description: "d".into(), schema: json!({"type": "object", "properties": {"symbol": {"type": "string"}}, "required": ["symbol"]}) }, risk: Risk::Safe, untrusted: false };
    for n in ["stock_quote", "web_search", "weather"] {
        let e = super::bridge::list_entry(&def(n));
        assert_eq!(e["_meta"]["anthropic/alwaysLoad"], true, "{n}: {e}");
        assert_eq!(e["inputSchema"]["required"][0], "symbol", "the schema is still sent: {e}");
    }
    for n in ["board_list", "media_play_3", "write_file"] {
        assert!(super::bridge::list_entry(&def(n)).get("_meta").is_none(), "{n} stays lazy");
    }
    let b = bench(false);
    let bridge = Bridge::start(b.gate.clone(), Path::new("/opt/iyakki/iyakki")).unwrap();
    let cfg: Value = serde_json::from_str(&std::fs::read_to_string(&bridge.config).unwrap()).unwrap();
    assert!(cfg["mcpServers"]["iyakki"].get("alwaysLoad").is_none(), "not the whole server");
}


/// KI-8024 / KI-8240: Claude Code lists MCP tools lazily, so the first `browser_open` had no `url` ("missing `url`"). The assistant's browser tools carry the
/// always-load mark, as the web tools do; unrelated tools and the Browser app's own `browser_*` controls stay lazy.
#[test]
fn the_assistants_browser_tools_are_listed_with_the_always_load_mark() {
    let def = |n: &str| ToolDef { spec: ToolSpec { name: n.into(), description: "d".into(), schema: json!({"type": "object", "properties": {"url": {"type": "string"}}, "required": ["url"]}) }, risk: Risk::Safe, untrusted: false };
    for n in crate::browsertools::TOOLS.iter().copied().chain(["browser_page"]) {
        let e = super::bridge::list_entry(&def(n));
        assert_eq!(e["_meta"]["anthropic/alwaysLoad"], true, "{n}: {e}");
        assert_eq!(e["inputSchema"]["required"][0], "url", "the schema is still sent: {e}");
    }
    for n in ["browser_proxy_set", "board_list", "write_file", "ide_browser_open"] {
        assert!(super::bridge::list_entry(&def(n)).get("_meta").is_none(), "{n} stays lazy");
    }
}

/// A tool set whose `browser_open` waits for the person's answer to a question the browser state holds (the "look at example.com" question), as the real
/// one does. `kind_hard` makes it a question that Auto never answers (a click or a typed text).
struct Asking {
    hard: bool,
    /// The question is about a whole site (false: one step, such as a payment).
    site: bool,
    state: Mutex<Option<Verdict>>,
    seen: Mutex<Vec<String>>,
}

impl Asking {
    fn new(hard: bool) -> Arc<Asking> {
        Arc::new(Asking { hard, site: true, state: Mutex::new(None), seen: Mutex::new(Vec::new()) })
    }
}

impl Tools for Asking {
    fn defs(&self) -> Vec<ToolDef> {
        vec![def("browser_open", Risk::Safe)]
    }
    fn call(&self, _name: &str, _args: &Value) -> Result<String, String> {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(v) = *self.state.lock().unwrap() {
                return if v == Verdict::Deny { Err("The person did not allow you to look at example.com.".into()) } else { Ok("Opened example.com (\"Example Domain\")".into()) };
            }
            if std::time::Instant::now() > end {
                return Err("nobody answered (the bug: the question never reached the chat)".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        format!("{name} {args}")
    }
    fn open_questions(&self) -> Vec<ToolQuestion> {
        if self.state.lock().unwrap().is_some() {
            return Vec::new();
        }
        vec![ToolQuestion { id: "bc7".into(), title: "Let the assistant look at example.com in your browser?".into(), text: "The assistant wants to read pages on example.com in your browser. It will not click or type.".into(), hard: self.hard, site: self.site, domain: "example.com".into() }]
    }
    fn answer_question(&self, id: &str, verdict: Verdict) {
        self.seen.lock().unwrap().push(format!("{id} {verdict:?}"));
        *self.state.lock().unwrap() = Some(verdict);
    }
}

fn asking_gate(tools: Arc<Asking>, auto: bool, timeout: Duration) -> (Arc<Gate>, Receiver<RunEvent>, Sender<(String, Verdict)>, Arc<AtomicBool>) {
    let (etx, rx) = channel();
    let (dtx, drx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let rig = Rig::new("asking");
    let gate = Arc::new(Gate::new(tools, auto, etx, Decisions::new(drx), Arc::new(Correlator::default()), cancel.clone(), timeout, "Claude Code", Arc::new(|_, _| {}), &rig.ws, 12_000));
    (gate, rx, dtx, cancel)
}

fn call_open(g: &Arc<Gate>) -> std::thread::JoinHandle<Result<String, String>> {
    let g = g.clone();
    std::thread::spawn(move || g.call_tool("browser_open", &json!({"url": "https://example.com"}), None))
}

fn next_card(rx: &Receiver<RunEvent>) -> (String, String, String) {
    loop {
        match rx.recv_timeout(Duration::from_secs(5)).expect("a card in the chat") {
            RunEvent::Approval { id, summary, detail, .. } => return (id, summary, detail),
            _ => continue,
        }
    }
}

/// The hang: the browser's "look at example.com" question was only in the Inbox, so the call waited ten minutes for an answer nobody could see. It is a card
/// in the chat now, and the person's answer reaches the browser's question.
#[test]
fn a_question_the_browser_asks_during_a_tool_call_becomes_a_card_in_the_chat() {
    let t = Asking::new(false);
    let (g, rx, dtx, _c) = asking_gate(t.clone(), false, Duration::from_secs(5));
    let h = call_open(&g);
    let (id, summary, detail) = next_card(&rx);
    assert!(summary.contains("look at example.com") && detail.contains("will not click or type"), "{summary} / {detail}");
    dtx.send((id, Verdict::Approve)).unwrap();
    assert_eq!(h.join().unwrap().unwrap(), "Opened example.com (\"Example Domain\")");
    assert_eq!(t.seen.lock().unwrap().as_slice(), ["bc7 Approve"]);

    let t = Asking::new(false);
    let (g, rx, dtx, _c) = asking_gate(t.clone(), false, Duration::from_secs(5));
    let h = call_open(&g);
    let (id, ..) = next_card(&rx);
    dtx.send((id, Verdict::Deny)).unwrap();
    assert!(h.join().unwrap().unwrap_err().contains("did not allow"));
    assert_eq!(t.seen.lock().unwrap().as_slice(), ["bc7 Deny"]);
}

/// Auto answers a look (read only) like any other soft card; a question that lets the assistant act still asks.
#[test]
fn auto_answers_a_look_question_but_not_one_that_acts() {
    let t = Asking::new(false);
    let (g, rx, _d, _c) = asking_gate(t.clone(), true, Duration::from_secs(5));
    assert!(call_open(&g).join().unwrap().is_ok());
    assert_eq!(t.seen.lock().unwrap().as_slice(), ["bc7 Approve"]);
    assert!(rx.try_iter().any(|e| matches!(e, RunEvent::Decision { approved: true, .. })), "the answer is shown");

    let t = Asking::new(true);
    let (g, rx, dtx, _c) = asking_gate(t.clone(), true, Duration::from_secs(5));
    let h = call_open(&g);
    let (id, ..) = next_card(&rx);
    assert!(t.seen.lock().unwrap().is_empty(), "nothing answered it by itself");
    dtx.send((id, Verdict::Deny)).unwrap();
    assert!(h.join().unwrap().is_err());
}

/// D-BROWSER-CARDS-1211 (owner: "Hands-off is hand-off"): in Hands-off the site questions (look, look and use) are not asked for any site and the audit says so
/// with the site; a step question (a payment, a sign-in hand-over) still asks, and every other mode still shows the site card.
#[test]
fn hands_off_asks_no_site_card_but_still_asks_a_step_and_other_modes_still_ask() {
    use crate::livemode::{LiveMode, Mode as Live};
    let make = |mode: Live, site: bool| {
        let t = Arc::new(Asking { hard: true, site, state: Mutex::new(None), seen: Mutex::new(Vec::new()) });
        let (etx, rx) = channel();
        let (dtx, drx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let rig = Rig::new("handsoffsite");
        let audit: Arc<Mutex<Vec<String>>> = Default::default();
        let a2 = audit.clone();
        let mut gate = Gate::new(t.clone(), false, etx, Decisions::new(drx), Arc::new(Correlator::default()), cancel, Duration::from_secs(5), "Claude Code", Arc::new(move |w, d| a2.lock().unwrap().push(format!("{w} {d}"))), &rig.ws, 12_000);
        gate.live = Some(LiveMode::new(mode));
        gate.allow_auto = true;
        (t, Arc::new(gate), rx, dtx, audit)
    };
    // Hands-off, a site question: no card, answered yes, audited with the site
    let (t, g, rx, _d, audit) = make(Live::HandsOff, true);
    assert!(call_open(&g).join().unwrap().is_ok());
    assert_eq!(t.seen.lock().unwrap().as_slice(), ["bc7 Approve"]);
    assert!(!rx.try_iter().any(|e| matches!(e, RunEvent::Approval { .. })), "no card was shown");
    assert!(audit.lock().unwrap().iter().any(|l| l.contains("hands-off: no card for example.com")), "{:?}", audit.lock().unwrap());
    // Hands-off, a step (payment, hand-over): still a card
    let (t, g, rx, dtx, _a) = make(Live::HandsOff, false);
    let h = call_open(&g);
    let (id, ..) = next_card(&rx);
    assert!(t.seen.lock().unwrap().is_empty());
    dtx.send((id, Verdict::Deny)).unwrap();
    assert!(h.join().unwrap().is_err());
    // Manual and Auto: the hard site card is still shown
    for mode in [Live::Ask, Live::Auto] {
        let (t, g, rx, dtx, _a) = make(mode, true);
        let h = call_open(&g);
        let (id, ..) = next_card(&rx);
        assert!(t.seen.lock().unwrap().is_empty());
        dtx.send((id, Verdict::Deny)).unwrap();
        assert!(h.join().unwrap().is_err());
    }
}

/// Never silence: a question nobody answers ends in a refusal with words, inside the card's time limit; Stop ends it at once.
#[test]
fn an_unanswered_browser_question_ends_the_call_with_words_and_stop_ends_it_at_once() {
    let t = Asking::new(false);
    let (g, _rx, _d, _c) = asking_gate(t.clone(), false, Duration::from_millis(400));
    let started = std::time::Instant::now();
    let e = call_open(&g).join().unwrap().unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert!(e.contains("did not allow"), "{e}");
    assert_eq!(t.seen.lock().unwrap().as_slice(), ["bc7 Deny"]);

    let t = Asking::new(false);
    let (g, rx, _d, cancel) = asking_gate(t.clone(), false, Duration::from_secs(60));
    let h = call_open(&g);
    next_card(&rx);
    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    let started = std::time::Instant::now();
    assert!(h.join().unwrap().is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
}

// ------------------------------------------------------------------------------------------------ KI-30200: the chat's own work folder never asks in Auto or Hands-off

/// A gate whose workspace is a chat's own scratch folder (`.../work/<person>/chat-<n>`), the live mode and "may use Auto" as given, with `write_file` offered
/// (what GitHub Copilot gets). Copilot's "Allow Auto" is off by default, which is the Lenovo case of 2026-12-16.
fn chat_folder_bench(mode: crate::livemode::Mode, allow: bool, tag: &str, scratch: bool) -> (Bench, PathBuf) {
    chat_folder_bench_at(mode, allow, tag, if scratch { &["work", "admin", "chat-1797475820-1"] } else { &["project"] })
}

/// The same gate at any folder under the rig's data directory.
fn chat_folder_bench_at(mode: crate::livemode::Mode, allow: bool, tag: &str, rel: &[&str]) -> (Bench, PathBuf) {
    let rig = Rig::new(tag);
    let ws = rel.iter().fold(rig.dir.clone(), |p, c| p.join(c));
    std::fs::create_dir_all(&ws).unwrap();
    let ws = ws.canonicalize().unwrap();
    let (etx, rx) = channel();
    let (dtx, drx) = channel();
    let log: Log = Default::default();
    let l2 = log.clone();
    let mut gate = Gate::new(rig.stub.clone(), false, etx, Decisions::new(drx), Arc::new(Correlator::default()), Arc::new(AtomicBool::new(false)), Duration::from_secs(5), "GitHub Copilot", Arc::new(move |k, d| l2.lock().unwrap().push(format!("{k} {d}"))), &ws, 12_000);
    gate.live = Some(crate::livemode::LiveMode::new(mode));
    gate.allow_auto = allow;
    gate.offer_write_file();
    (Bench { gate: Arc::new(gate), rx, dtx, audit: log, ws: ws.clone(), stub: rig.stub.clone() }, ws)
}

/// Owner decision 2026-12-16 (F-IDE-38, F-ASSIST-14, KI-30200): only Hands-off acts in the chat folder without a card.
#[test]
fn hands_off_writes_reads_and_deletes_in_the_chats_own_folder_without_a_card_and_audits_each_by_tool_and_path() {
    use crate::livemode::Mode as Live;
    let (b, ws) = chat_folder_bench(Live::HandsOff, false, "cf-ho", true);
    let path = ws.join("adopted-city.md").display().to_string();
    let r = b.gate.call_tool("write_file", &json!({"path": path, "content": "the story"}), Some("w1".into()));
    assert!(r.is_ok(), "{r:?}");
    // a relative path is inside too
    assert!(b.gate.call_tool("write_file", &json!({"path": "two.md", "content": "x"}), Some("w2".into())).is_ok());
    assert!(b.gate.call_tool("read_file", &json!({"path": path}), Some("r1".into())).is_ok());
    assert!(b.gate.call_tool("delete_file", &json!({"path": path}), Some("d1".into())).is_ok(), "delete in the chat folder");
    assert!(b.gate.call_tool("delete_file", &json!({"path": "two.md"}), Some("d2".into())).is_ok(), "a relative delete");
    assert_eq!(b.stub.ran.lock().unwrap().len(), 5, "all five ran, no card");
    let a = b.audit.lock().unwrap().join("\n");
    for w in ["write_file", "read_file", "delete_file", "adopted-city.md", "two.md", "chat folder"] {
        assert!(a.contains(w), "{w}: {a}");
    }
    assert!(!a.contains("the story"), "names only, never the content: {a}");
}

#[test]
fn auto_approve_safe_asks_a_card_for_a_write_and_a_delete_in_the_chat_folder_and_audits_the_answer() {
    use crate::livemode::Mode as Live;
    for (mode, tag) in [(Live::Auto, "cf-auto"), (Live::Ask, "cf-ask2")] {
        let (b, ws) = chat_folder_bench(mode, false, tag, true);
        for (name, args) in [("write_file", json!({"path": ws.join("a.md").display().to_string(), "content": "x"})), ("delete_file", json!({"path": ws.join("a.md").display().to_string()}))] {
            let g = b.gate.clone();
            let n = name;
            let h = std::thread::spawn(move || g.call_tool(n, &args, Some("c1".into())));
            let (id, ..) = next_approval(&b);
            b.dtx.send((id, Verdict::Deny)).unwrap();
            assert!(h.join().unwrap().is_err(), "{mode:?} {name}: the card was shown and denied");
        }
        assert!(b.stub.ran.lock().unwrap().is_empty(), "{mode:?}: nothing ran");
        let a = b.audit.lock().unwrap().join("\n");
        assert!(a.contains("delete_file") && a.contains("denied") && !a.contains("chat folder"), "{mode:?}: {a}");
    }
}

#[test]
fn hands_off_still_asks_for_a_write_or_delete_outside_the_chat_folder_for_vault_and_key_paths_and_for_other_never_calls() {
    use crate::livemode::Mode as Live;
    let denied_after_card = |b: &Bench, name: &'static str, args: Value, why: &str| {
        let g = b.gate.clone();
        let h = std::thread::spawn(move || g.call_tool(name, &args, Some("c1".into())));
        let (id, ..) = next_approval(b);
        b.dtx.send((id, Verdict::Deny)).unwrap();
        assert!(h.join().unwrap().is_err(), "{why}");
        assert!(b.stub.ran.lock().unwrap().is_empty(), "{why}: nothing ran");
        assert!(b.audit.lock().unwrap().join("\n").contains(name), "{why}: audited");
    };
    let (b, ws) = chat_folder_bench(Live::HandsOff, false, "cf-out", true);
    let other = ws.parent().unwrap().join("notes.md").display().to_string();
    denied_after_card(&b, "write_file", json!({"path": other, "content": "x"}), "the person's other files");
    denied_after_card(&b, "delete_file", json!({"path": other}), "delete of another folder's file");
    denied_after_card(&b, "delete_file", json!({"path": "../notes.md"}), "delete with a .. path");
    denied_after_card(&b, "delete_file", json!({"path": "/etc/hosts"}), "delete of a system file");
    for p in ["vault/secrets.db", ".ssh/id_ed25519", "server.key", "cert.pem"] {
        denied_after_card(&b, "delete_file", json!({"path": ws.join(p).display().to_string()}), p);
        denied_after_card(&b, "write_file", json!({"path": ws.join(p).display().to_string(), "content": "x"}), p);
    }
    // a project workspace (not a chat folder) without a Hands-off scope: the card stays
    let (b, ws) = chat_folder_bench(Live::HandsOff, false, "cf-proj", false);
    denied_after_card(&b, "write_file", json!({"path": ws.join("a.md").display().to_string(), "content": "x"}), "no scratch folder, no scope");
    denied_after_card(&b, "delete_file", json!({"path": ws.join("a.md").display().to_string()}), "no scratch folder, no scope");
    // the never lists keep asking even in the chat folder
    let (b, _) = chat_folder_bench(Live::HandsOff, true, "cf-never", true);
    denied_after_card(&b, "k8s_delete", json!({"namespace": "iyakki"}), "cluster delete");
}

/// Owner clarification 2026-12-16: each app has its folder; a global location asks; another app's folder is refused; a file goes to another app through that app's tool.
#[test]
fn hands_off_acts_freely_in_the_apps_own_folder_asks_for_a_global_location_refuses_another_apps_folder_and_the_send_route_keeps_its_card() {
    use crate::livemode::Mode as Live;
    let (etx, _rx) = channel();
    let (_dtx, drx) = channel();
    let rig = Rig::new("cf-app");
    let home = rig.dir.join("home");
    let own = home.join(".data").join("notes");
    let other = home.join(".data").join("tales");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let own = own.canonicalize().unwrap();
    let other = other.canonicalize().unwrap();
    let log: Log = Default::default();
    let l2 = log.clone();
    let mut gate = Gate::new(rig.stub.clone(), false, etx, Decisions::new(drx), Arc::new(Correlator::default()), Arc::new(AtomicBool::new(false)), Duration::from_secs(5), "GitHub Copilot", Arc::new(move |k, d| l2.lock().unwrap().push(format!("{k} {d}"))), &own, 12_000);
    gate.live = Some(crate::livemode::LiveMode::new(Live::HandsOff));
    gate.offer_write_file();
    let g = Arc::new(gate);
    // its own folder: no card, audited
    assert!(g.call_tool("write_file", &json!({"path": own.join("a.md").display().to_string(), "content": "x"}), Some("a1".into())).is_ok());
    assert!(g.call_tool("delete_file", &json!({"path": "a.md"}), Some("a2".into())).is_ok());
    let a = log.lock().unwrap().join("\n");
    assert!(a.contains("extagent.chat_folder") && a.contains("a.md"), "{a}");
    // another app's folder: refused outright, nothing ran beyond the two
    for (n, args) in [("write_file", json!({"path": other.join("s.md").display().to_string(), "content": "x"})), ("delete_file", json!({"path": other.join("s.md").display().to_string()})), ("write_file", json!({"path": "../tales/s.md", "content": "x"}))] {
        let e = g.call_tool(n, &args, Some("o1".into())).unwrap_err();
        assert!(e.contains("another app") || e.contains("folder of another app"), "{n}: {e}");
    }
    assert_eq!(rig.stub.ran.lock().unwrap().len(), 2, "nothing reached another app's folder");
    assert!(log.lock().unwrap().join("\n").contains("another app's folder"), "refusals are audited");
}

#[test]
fn hands_off_asks_a_card_for_a_global_location_and_for_the_send_to_app_route() {
    use crate::livemode::Mode as Live;
    let (b, ws) = chat_folder_bench(Live::HandsOff, false, "cf-glob", true);
    let ask = |name: &'static str, args: Value| {
        let g = b.gate.clone();
        let h = std::thread::spawn(move || g.call_tool(name, &args, Some("c1".into())));
        let (id, ..) = next_approval(&b);
        b.dtx.send((id, Verdict::Deny)).unwrap();
        assert!(h.join().unwrap().is_err(), "{name}");
    };
    // the person's shared files area (a global location) asks
    ask("write_file", json!({"path": "/home/admin/Documents/a.md", "content": "x"}));
    // handing a file to another app: that app's own tool asks per its own class, with the path from the app's folder
    ask("app_open", json!({"app": "tales", "path": ws.join("story.md").display().to_string()}));
    assert!(b.stub.ran.lock().unwrap().is_empty());
}

/// A gate over a fixed list of tools (the listing of the MCP server only reads the definitions).
fn test_gate_with(defs: Vec<ToolDef>) -> Gate {
    struct Fixed(Vec<ToolDef>);
    impl Tools for Fixed {
        fn defs(&self) -> Vec<ToolDef> {
            self.0.clone()
        }
        fn call(&self, _: &str, _: &Value) -> Result<String, String> {
            Ok("done".into())
        }
        fn describe(&self, name: &str, _: &Value) -> String {
            name.to_string()
        }
    }
    let (etx, _erx) = channel();
    let (_dtx, drx) = channel();
    Gate::new(Arc::new(Fixed(defs)), false, etx, Decisions::new(drx), Arc::new(Correlator::default()), Arc::new(AtomicBool::new(false)), Duration::from_secs(1), "Claude Code", Arc::new(|_, _| {}), Path::new("/nonexistent-iyakki-test"), 12_000)
}


/// F-ASSIST-58 (owner 2026-12-16, "this should be made generic"): the bridge keeps no list of tool names. An app declares its tools once (`iyakki-toolreg`); the
/// bridge reads the declaration: `alwaysLoad` from `always_load`, `anthropic/searchHint` from the words and the purpose, the purpose first in the description.
/// A made-up third-party app with one tool, a helper and a skill shows up with no change in the bridge. (The built-in Tales and `app_open` declarations are
/// checked against the real chat tools in `iyakki-apps`, test `the_story_save_and_app_open_tools_are_always_loaded_and_carry_search_hints`.)
#[test]
fn a_third_party_app_shows_up_in_tools_list_with_hints_and_in_skill_selection_with_no_bridge_code() {
    use iyakki_toolreg::{global, AppDecl, SkillDecl, Source, ToolDecl};
    let decl = AppDecl::new("acmeshop")
        .tool(ToolDecl::new("order_add", "Use when the person asks to order something from Acme").words(&["order", "buy from acme"]).always())
        .tool(ToolDecl::new("order_list", "Use when the person asks what was ordered"))
        .skill(SkillDecl::new("ordering", "Ordering from Acme", "To order, call acmeshop__order_add with the item; then say the order number.").triggers(&["acme"]).tools(&["order_add"]));
    global().write().unwrap().register(decl, Source::Package).unwrap();
    let def = |n: &str, d: &str| ToolDef { spec: ToolSpec { name: n.into(), description: d.into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Ask, untrusted: true };
    // tools/list
    let add = super::bridge::list_entry(&def("acmeshop__order_add", "Place an order (app acmeshop)"));
    assert_eq!(add["_meta"]["anthropic/alwaysLoad"], true, "{add}");
    let hint = add["_meta"]["anthropic/searchHint"].as_str().unwrap_or("").to_lowercase();
    assert!(hint.contains("buy from acme") && hint.contains("order"), "{hint}");
    let text = add["description"].as_str().unwrap();
    assert!(text.starts_with("Use when the person asks to order something from Acme"), "the purpose comes first: {text}");
    assert!(text.contains("Place an order"), "the tool's own description follows: {text}");
    let list = super::bridge::list_entry(&def("acmeshop__order_list", "List orders"));
    assert!(list["_meta"].get("anthropic/alwaysLoad").is_none(), "{list}");
    assert!(list["_meta"]["anthropic/searchHint"].as_str().unwrap().contains("what was ordered"), "{list}");
    // a tool nobody declared stays lazy, unhinted and unchanged
    let other = super::bridge::list_entry(&def("acmeshop__order_secret", "Not declared"));
    assert!(other.get("_meta").is_none() && other["description"] == "Not declared", "{other}");
    // the same declaration, through the handler of the MCP server
    let gate = test_gate_with(vec![def("acmeshop__order_add", "Place an order (app acmeshop)")]);
    let r = super::bridge::handle(&gate, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    let tools = r["result"]["tools"].as_array().unwrap();
    let t = tools.iter().find(|t| t["name"] == "acmeshop__order_add").expect("listed");
    assert_eq!(t["_meta"]["anthropic/alwaysLoad"], true);
    // skill selection
    let picked = crate::skills::app_skills("please buy it from Acme", &[], &|_| true, 2);
    assert_eq!(picked.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["acmeshop-ordering"]);
    assert!(picked[0].body.contains("acmeshop__order_add"));
    assert!(crate::skills::app_skills("please buy it from Acme", &[], &|a| a != "acmeshop", 2).is_empty(), "an app the person may not use offers no skill");
    assert!(crate::skills::app_skills("unrelated request", &[], &|_| true, 2).is_empty());
    global().write().unwrap().remove("acmeshop");
    assert!(super::bridge::list_entry(&def("acmeshop__order_add", "x")).get("_meta").is_none(), "removing the app removes its hints");
}

// ------------------------------------------------------------------------------------------------ KI-32300: the vendor's session is gone

const LOST_LINE: &str = "The earlier session of the agent was gone, so I started a new one with this chat's history.";

fn lost_rig(tag: &str) -> (Rig, Arc<dyn ExternalAgent>) {
    let rig = Rig::new(tag);
    let p = super::fake::claude_lost_session(&rig.dir);
    let agent: Arc<dyn ExternalAgent> = Arc::new(ClaudeCode::new(AgentCfg { command: p.display().to_string(), ..Default::default() }));
    (rig, agent)
}

fn calls(rig: &Rig) -> Vec<(String, String)> {
    let t = std::fs::read_to_string(rig.dir.join("calls.txt")).unwrap_or_default();
    let l: Vec<&str> = t.lines().collect();
    l.chunks(2).map(|c| (c[0].to_string(), c.get(1).unwrap_or(&"").to_string())).collect()
}

#[test]
fn a_lost_vendor_session_starts_a_new_one_with_the_chat_history_and_says_so_in_one_line() {
    let (rig, agent) = lost_rig("lost1");
    let mut r = rig.request(agent, "retry");
    r.resume = Some("d8545a72-183f-4fc1-9130-e659abd79a98".into());
    r.fresh_prompt = Some(Arc::new(|| "EARLIER CHAT\nPerson: create a story\nAssistant: done\n\nNow: retry".into()));
    let ev = collect(&start(r));
    assert!(matches!(ev.last().unwrap(), RunEvent::Final { text } if text == "fresh answer"), "{ev:?}");
    let c = calls(&rig);
    assert_eq!(c.len(), 2, "one resume, one automatic retry: {c:?}");
    assert_eq!(c[0].0, "resume=d8545a72-183f-4fc1-9130-e659abd79a98");
    assert_eq!(c[1].0, "resume=-", "the stale id is dropped");
    assert!(c[1].1.contains("Person: create a story") && c[1].1.contains("Now: retry"), "the chat's own history is the prompt: {c:?}");
    let said: Vec<&String> = ev.iter().filter_map(|e| if let RunEvent::Note { text } = e { Some(text) } else { None }).collect();
    assert_eq!(said.iter().filter(|t| t.as_str() == LOST_LINE).count(), 1, "{said:?}");
    assert!(!said.iter().any(|t| t.contains("No conversation found")), "the vendor's red words are not shown: {said:?}");
    assert!(!ev.iter().any(|e| matches!(e, RunEvent::Failed { .. })), "{ev:?}");
    assert_eq!(rig.sessions.lock().unwrap().last().unwrap(), "sess-fresh", "the new session id is the one kept");
    let log = rig.audit.lock().unwrap().join("\n");
    assert!(log.contains("extagent.session_lost"), "{log}");
    assert!(!log.contains("Person: create a story") && !log.contains("d8545a72"), "no content and no id in the audit line: {log}");
}

#[test]
fn the_automatic_retry_happens_once_and_the_second_failure_is_shown_in_words() {
    let (rig, agent) = lost_rig("lost2");
    let mut r = rig.request(agent, "retry");
    r.resume = Some("old-id".into());
    r.fresh_prompt = Some(Arc::new(|| "EARLIER CHAT NOFRESH".into()));
    let ev = collect(&start(r));
    assert_eq!(calls(&rig).len(), 2, "never a third start");
    let why = failed(&ev);
    assert!(why.contains("No conversation found"), "the second failure is shown, not hidden: {why}");
}

#[test]
fn a_start_without_a_resume_id_is_not_retried_and_a_failure_without_the_phrase_is_untouched() {
    let (rig, agent) = lost_rig("lost3");
    let mut r = rig.request(agent, "NOFRESH");
    r.fresh_prompt = Some(Arc::new(|| "should never be used NOFRESH".into()));
    let ev = collect(&start(r));
    assert_eq!(calls(&rig).len(), 1, "no resume id: nothing to drop, nothing to retry");
    assert!(failed(&ev).contains("No conversation found"));
}

#[test]
fn without_a_history_the_lost_session_starts_again_with_the_message_itself() {
    let (rig, agent) = lost_rig("lost4");
    let mut r = rig.request(agent, "just this message");
    r.resume = Some("old-id".into());
    let ev = collect(&start(r));
    let c = calls(&rig);
    assert_eq!(c.len(), 2);
    assert_eq!(c[1].1, "just this message");
    assert!(matches!(ev.last().unwrap(), RunEvent::Final { .. }), "{ev:?}");
}

// ------------------------------------------------------------------------------------------------ KI-32000: the folder the Chat app's agent really runs in

/// Lenovo 2026-12-17 (pack1216e): the chat's agent runs in `<data>/assistant-work/admin/chat` (the one definition is `strategy::chat_own_folder`); Claude Code sent
/// `Write` with `file_path`, `Read`, and the iyakki tools `write_file` and `delete_file`. Hands-off answers all of them inside it, with the audit line.
#[test]
fn hands_off_answers_claude_codes_write_read_and_delete_in_the_folder_the_chat_really_runs_in() {
    use crate::livemode::Mode as Live;
    let (b, ws) = chat_folder_bench_at(Live::HandsOff, false, "cf-real", &["assistant-work", "admin", "chat"]);
    let file = ws.join("notes.txt").display().to_string();
    let r = b.gate.approve(&json!({"tool_name": "Write", "tool_use_id": "w1", "input": {"file_path": file, "content": "one\ntwo\nthree\n"}}));
    assert_eq!(r["behavior"], "allow", "Write in the chat folder needs no card: {r}");
    assert_eq!(b.gate.approve(&json!({"tool_name": "Read", "tool_use_id": "r1", "input": {"file_path": file}}))["behavior"], "allow");
    assert!(b.gate.call_tool("write_file", &json!({"path": file, "content": "x"}), Some("w2".into())).is_ok(), "the iyakki write_file");
    assert!(b.gate.call_tool("delete_file", &json!({"path": file}), Some("d1".into())).is_ok(), "delete_file with the whole device path");
    let a = b.audit.lock().unwrap().join("\n");
    assert!(a.contains("chat folder") && a.contains("notes.txt") && a.contains("delete_file") && a.contains("Write"), "the audit line names the tool, the path and the folder: {a}");
    assert!(!a.contains("approved by user"), "no card was answered by the person: {a}");
}

#[test]
fn the_folder_the_chat_really_runs_in_still_asks_in_manual_and_auto_and_for_everything_outside_it() {
    use crate::livemode::Mode as Live;
    for (mode, tag) in [(Live::Ask, "cf-real-ask"), (Live::Auto, "cf-real-auto")] {
        let (b, ws) = chat_folder_bench_at(mode, false, tag, &["assistant-work", "admin", "chat"]);
        let file = ws.join("notes.txt").display().to_string();
        let h = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "w1", "input": {"file_path": file, "content": "x"}}));
        let (id, summary, _) = next_approval(&b);
        assert!(summary.contains("wants to change"), "{mode:?}: {summary}");
        b.dtx.send((id, Verdict::Deny)).unwrap();
        assert_eq!(h.join().unwrap()["behavior"], "deny", "{mode:?}");
    }
    let (b, ws) = chat_folder_bench_at(Live::HandsOff, false, "cf-real-out", &["assistant-work", "admin", "chat"]);
    let outside = [ws.parent().unwrap().join("other-app").join("a.txt"), ws.parent().unwrap().parent().unwrap().join("notes.txt"), ws.join("vault").join("k.txt"), ws.join(".ssh").join("id_ed25519")];
    for p in outside {
        let h = ask_in_thread(&b.gate, json!({"tool_name": "Write", "tool_use_id": "o1", "input": {"file_path": p.display().to_string(), "content": "x"}}));
        // a path outside the workspace is refused outright; a vault or key path inside it asks a card
        match b.rx.recv_timeout(Duration::from_secs(5)) {
            Ok(RunEvent::Approval { id, .. }) => b.dtx.send((id, Verdict::Deny)).unwrap(),
            _ => {}
        }
        assert_eq!(h.join().unwrap()["behavior"], "deny", "{}", p.display());
    }
    // Claude Code's shell asks for everything the words of the command do not prove to be inside the folder (KI-32800)
    for (n, cmd) in ["rm ../notes.txt", "rm -rf .", "rm notes.txt; ls", "rm vault/k.txt", "ls"].iter().enumerate() {
        let h = ask_in_thread(&b.gate, json!({"tool_name": "Bash", "tool_use_id": format!("s{n}"), "input": {"command": cmd}}));
        let (id, ..) = next_approval(&b);
        b.dtx.send((id, Verdict::Deny)).unwrap();
        assert_eq!(h.join().unwrap()["behavior"], "deny", "{cmd}");
    }
}

/// KI-32800 (Hands-off, Claude Code's own Bash): `rm notes.txt` in the folder the chat runs in is answered like `delete_file`, with the audit line; in Manual and
/// Auto it is still a card.
#[test]
fn hands_off_answers_claude_codes_plain_rm_of_a_file_in_the_chats_own_folder_and_asks_in_every_other_mode() {
    use crate::livemode::Mode as Live;
    let (b, ws) = chat_folder_bench_at(Live::HandsOff, false, "cf-bash-rm", &["assistant-work", "admin", "chat"]);
    std::fs::write(ws.join("notes.txt"), "x").unwrap();
    let r = b.gate.approve(&json!({"tool_name": "Bash", "tool_use_id": "b1", "input": {"command": "rm notes.txt"}}));
    assert_eq!(r["behavior"], "allow", "{r}");
    let a = b.audit.lock().unwrap().join("\n");
    assert!(a.contains("extagent.chat_folder") && a.contains("rm notes.txt") && !a.contains("approved by user"), "{a}");
    for (mode, tag) in [(Live::Ask, "cf-bash-ask"), (Live::Auto, "cf-bash-auto")] {
        let (b, _) = chat_folder_bench_at(mode, false, tag, &["assistant-work", "admin", "chat"]);
        let h = ask_in_thread(&b.gate, json!({"tool_name": "Bash", "tool_use_id": "s1", "input": {"command": "rm notes.txt"}}));
        let (id, ..) = next_approval(&b);
        b.dtx.send((id, Verdict::Deny)).unwrap();
        assert_eq!(h.join().unwrap()["behavior"], "deny", "{mode:?}");
    }
}

// ------------------------------------------------------------------------------------------------ KI-32004 / F-ASSIST-57: `ask_user` through the bridge

/// A window that draws questions: the tool set offers `ask_user` and keeps the typed answers by call (what the Chat app's session does).
struct QStub {
    inner: Stub,
    answers: Mutex<std::collections::HashMap<String, String>>,
}

impl Tools for QStub {
    fn defs(&self) -> Vec<ToolDef> {
        let mut d = self.inner.defs();
        d.push(ToolDef { spec: ToolSpec { name: "ask_user".into(), description: "Ask the person a question and WAIT for the answer.".into(), schema: json!({"type": "object", "properties": {"question": {"type": "string"}}}) }, risk: Risk::Safe, untrusted: false });
        d
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        self.inner.call(name, args)
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        self.inner.describe(name, args)
    }
    fn blocking_questions(&self) -> bool {
        true
    }
    fn take_question_answer(&self, call: &str) -> Option<String> {
        self.answers.lock().unwrap().remove(call)
    }
}

fn question_bench(tools: Arc<QStub>) -> Bench {
    let rig = Rig::new("askq");
    let (etx, rx) = channel();
    let (dtx, drx) = channel();
    let log: Log = Default::default();
    let l2 = log.clone();
    let gate = Arc::new(Gate::new(tools, false, etx, Decisions::new(drx), Arc::new(Correlator::default()), Arc::new(AtomicBool::new(false)), Duration::from_secs(5), "Claude Code", Arc::new(move |k, d| l2.lock().unwrap().push(format!("{k} {d}"))), &rig.ws, 4000));
    Bench { gate, rx, dtx, audit: log, ws: rig.ws.clone(), stub: rig.stub.clone() }
}

fn grpc(g: &Gate, id: u64, method: &str, params: Value) -> Value {
    super::bridge::handle(g, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).expect("an answer")
}

#[test]
fn ask_user_is_listed_always_loaded_with_a_hint_and_tells_the_model_to_use_it_instead_of_askuserquestion() {
    let b = question_bench(Arc::new(QStub { inner: Stub::default(), answers: Default::default() }));
    let list = grpc(&b.gate, 1, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let e = tools.iter().find(|t| t["name"] == "ask_user").expect("ask_user is listed");
    assert_eq!(e["_meta"]["anthropic/alwaysLoad"], true, "always in the prompt, not behind Claude Code's tool search");
    assert!(e["_meta"]["anthropic/searchHint"].as_str().unwrap_or("").contains("choices"), "{e}");
    assert!(e["description"].as_str().unwrap().contains("AskUserQuestion"), "{e}");
    // a window that draws no question is not offered the tool
    let plain = bench(false);
    let list = grpc(&plain.gate, 2, "tools/list", json!({}));
    assert!(!list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "ask_user"), "not offered where nothing can draw the card");
    assert!(matches!(classify("AskUserQuestion", &json!({}), &b.ws), Class::Deny(m) if m.contains("ask_user") && m.contains("chat")), "the refusal names the tool");
}

#[test]
fn an_ask_user_call_shows_the_question_card_waits_for_the_pick_and_returns_it_to_the_model() {
    let tools = Arc::new(QStub { inner: Stub::default(), answers: Default::default() });
    let b = question_bench(tools.clone());
    let g = b.gate.clone();
    let args = json!({"question": "Which colour?", "kind": "choice", "options": [{"id": "red", "label": "Red"}, {"id": "blue", "label": "Blue"}]});
    let h = std::thread::spawn(move || grpc(&g, 7, "tools/call", json!({"name": "ask_user", "arguments": args, "_meta": {"claudecode/toolUseId": "toolu_q1"}})));
    let (id, summary, detail) = next_approval(&b);
    assert_eq!(id, "toolu_q1", "the card sits under the tool block");
    assert_eq!(summary, "Which colour?");
    let q: iyakki_core_api::askuser::Question = serde_json::from_str(&detail).expect("the detail is the checked question as JSON, as the built-in run raises it");
    assert_eq!(q.options.len(), 2);
    // the person picks Blue in the Chat app: the wire answer is stored under the call, then the card is decided
    tools.answers.lock().unwrap().insert(id.clone(), iyakki_core_api::askuser::encode_wire(&iyakki_core_api::askuser::Answer::ids(&["blue"])));
    b.dtx.send((id, Verdict::Approve)).unwrap();
    let r = h.join().unwrap();
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(text.contains("Blue") && text.contains("blue"), "the model reads the pick: {text}");
    let a = b.audit.lock().unwrap().join("\n");
    assert!(a.contains("extagent.question") && a.contains("answered") && !a.contains("Blue"), "the audit never holds the answer: {a}");
    assert!(b.stub.ran.lock().unwrap().is_empty() && tools.inner.ran.lock().unwrap().is_empty(), "the tool itself never runs");
}

#[test]
fn a_skipped_or_wrong_ask_user_ends_in_words_for_the_model_and_a_call_without_a_question_is_refused() {
    let tools = Arc::new(QStub { inner: Stub::default(), answers: Default::default() });
    let b = question_bench(tools.clone());
    let args = json!({"question": "Go on?", "kind": "yes_no"});
    let g = b.gate.clone();
    let a2 = args.clone();
    let h = std::thread::spawn(move || grpc(&g, 8, "tools/call", json!({"name": "ask_user", "arguments": a2})));
    let (id, ..) = next_approval(&b);
    b.dtx.send((id, Verdict::Deny)).unwrap();
    let r = h.join().unwrap();
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("skipped"), "{r}");
    // an answer that is not one of the options is refused with the reason
    let g = b.gate.clone();
    let h = std::thread::spawn(move || grpc(&g, 9, "tools/call", json!({"name": "ask_user", "arguments": args, "_meta": {"claudecode/toolUseId": "t2"}})));
    let (id, ..) = next_approval(&b);
    tools.answers.lock().unwrap().insert(id.clone(), iyakki_core_api::askuser::encode_wire(&iyakki_core_api::askuser::Answer::ids(&["maybe"])));
    b.dtx.send((id, Verdict::Approve)).unwrap();
    let r = h.join().unwrap();
    assert_eq!(r["result"]["isError"], true, "{r}");
    // no question at all
    let r = grpc(&b.gate, 10, "tools/call", json!({"name": "ask_user", "arguments": {"options": ["A"]}}));
    assert_eq!(r["result"]["isError"], true);
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("question"));
}

// Lane lvfix2 (KI-32001, written before the code): Claude Code's own Bash tool needs a POSIX shell: it looks at SHELL and PATH of the process the bridge starts, which is
// cut down to a few variables. On the device (pack 1216e) it said "No suitable shell found". The child gets SHELL (a shell that exists in this image) and a PATH that
// holds /bin and /usr/bin; nothing else is widened (the person's tokens are still not inherited, Bash is still policy-gated by the agent's own rules).
#[test]
fn the_child_of_the_bridge_gets_a_posix_shell_and_a_path_that_reaches_it_and_nothing_else_is_inherited() {
    let rig = Rig::new("shell");
    let env_guard = iyakki_testkit::EnvGuard::set(&[("PATH", Some("/opt/only-here")), ("SHELL", None), ("GH_TOKEN", Some("host-gh-token-should-not-pass"))]);
    let _ = collect(&start(rig.request(rig.claude(), "say hello")));
    drop(env_guard);
    let env = std::fs::read_to_string(rig.dir.join("env.txt")).unwrap();
    let var = |k: &str| env.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(str::to_string);
    let shell = var("SHELL").expect("SHELL is set for the child");
    assert!(shell.starts_with('/') && Path::new(&shell).exists() && ["sh", "bash", "dash", "ash", "zsh"].contains(&Path::new(&shell).file_name().unwrap().to_str().unwrap()), "{shell}");
    assert_eq!(var("CLAUDE_CODE_SHELL").as_deref(), Some(shell.as_str()), "the CLI's own override names the same shell");
    let path = var("PATH").expect("PATH is set");
    let dirs: Vec<&str> = path.split(':').collect();
    assert!(dirs.contains(&"/opt/only-here") && dirs.contains(&"/usr/bin") && dirs.contains(&"/bin"), "the person's own folders stay and the shell's folders are there: {path}");
    assert!(!env.contains("host-gh-token"), "nothing else is inherited");
}

#[test]
fn the_shell_is_the_best_posix_shell_the_image_has_and_the_path_keeps_the_persons_folders_first() {
    assert_eq!(proc::posix_shell(|p| p == "/bin/sh" || p == "/usr/bin/bash"), Some("/usr/bin/bash"), "bash before sh");
    assert_eq!(proc::posix_shell(|p| p == "/bin/sh"), Some("/bin/sh"), "a BusyBox image has /bin/sh only");
    assert_eq!(proc::posix_shell(|_| false), None);
    assert_eq!(proc::path_with_base(None), "/usr/bin:/bin");
    assert_eq!(proc::path_with_base(Some("/opt/x:/usr/bin")), "/opt/x:/usr/bin:/bin");
    assert_eq!(proc::path_with_base(Some("/bin:/usr/bin:/usr/local/bin")), "/bin:/usr/bin:/usr/local/bin");
    assert_eq!(proc::path_with_base(Some(":/opt/x::")), "/opt/x:/usr/bin:/bin");
}

// Lane lvshim (KI-34201, written before the code): on an image whose only shell is BusyBox `sh`, Claude Code drops SHELL because the path holds neither `bash` nor `zsh`.
// The core writes a tiny script named `bash` into a private folder of the run (0700, the file 0755) that execs /bin/sh, points SHELL and CLAUDE_CODE_SHELL at it and puts
// its folder first in the child's PATH; the folder is gone after the run; one audit line names the path.
#[test]
fn a_busybox_only_image_gets_a_private_bash_shim_for_the_run_and_it_is_removed_after() {
    let _shared = iyakki_testkit::lock(iyakki_testkit::names::ENV);
    let rig = Rig::new("shim");
    *proc::TEST_SHELLS.lock().unwrap() = Some(vec!["/bin/sh"]);
    let _ = collect(&start(rig.request(rig.claude(), "say hello")));
    *proc::TEST_SHELLS.lock().unwrap() = None;
    let read = |n: &str| std::fs::read_to_string(rig.dir.join(n)).unwrap_or_default();
    let env = read("env.txt");
    let var = |k: &str| env.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(str::to_string);
    let shell = var("SHELL").expect("SHELL is set");
    assert!(shell.ends_with("/bash"), "passes the 'contains bash' test of Claude Code: {shell}");
    assert_ne!(shell, "/bin/bash");
    assert_eq!(var("CLAUDE_CODE_SHELL").as_deref(), Some(shell.as_str()));
    let dir = Path::new(&shell).parent().unwrap().display().to_string();
    assert!(var("PATH").unwrap().starts_with(&format!("{dir}:")), "the shim folder is first: {}", var("PATH").unwrap());
    assert!(read("shelldir.txt").starts_with("drwx------"), "private folder: {}", read("shelldir.txt"));
    assert!(read("shellfile.txt").starts_with("-rwxr-xr-x"), "executable script: {}", read("shellfile.txt"));
    let body = read("shellbody.txt");
    assert!(body.starts_with("#!/bin/sh\n") && body.contains("exec /bin/sh"), "{body}");
    assert!(read("shimout.txt").contains("shim-ran-arg0-arg1"), "bash-only flags are dropped, -c and its words reach sh: {}", read("shimout.txt"));
    assert!(!Path::new(&shell).exists() && !Path::new(&dir).exists(), "the folder is removed after the run");
    let audit = rig.audit.lock().unwrap().join("\n");
    assert!(audit.contains("extagent.shell_shim") && audit.contains(&shell), "{audit}");
}

#[test]
fn an_image_with_real_bash_or_zsh_gets_no_shim() {
    let _shared = iyakki_testkit::lock(iyakki_testkit::names::ENV);
    let rig = Rig::new("noshim");
    *proc::TEST_SHELLS.lock().unwrap() = Some(vec!["/bin/sh", "/usr/bin/bash"]);
    let _ = collect(&start(rig.request(rig.claude(), "say hello")));
    *proc::TEST_SHELLS.lock().unwrap() = None;
    let env = std::fs::read_to_string(rig.dir.join("env.txt")).unwrap();
    assert!(env.lines().any(|l| l == "SHELL=/usr/bin/bash"), "{env}");
    assert!(!rig.audit.lock().unwrap().join("\n").contains("shell_shim"));
}

#[test]
fn the_shim_script_drops_bash_only_flags_and_keeps_the_rest() {
    let dir = tmp("shimscript");
    let shim = proc::ShimDir::create(&dir, "/bin/sh").unwrap();
    let run = |args: &[&str]| {
        let o = std::process::Command::new(&shim.bash).args(args).output().unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    assert_eq!(run(&["-c", "echo $0 $1", "a", "b"]), "a b\n");
    assert_eq!(run(&["--norc", "--noprofile", "-c", "echo hi"]), "hi\n");
    assert_eq!(run(&["-l", "-i", "--login", "-c", "echo hi"]), "hi\n");
    assert_eq!(run(&["-lc", "echo hi"]), "hi\n");
    assert_eq!(run(&["--rcfile", "/nonexistent", "-c", "echo hi"]), "hi\n");
    assert_eq!(run(&["-O", "extglob", "-c", "echo hi"]), "hi\n");
    assert_eq!(run(&["-e", "-c", "false; echo reached"]), "");
    drop(shim);
}

/// KI-37500: the core's broker names an app's tool `<app>__<tool>` (`tales__tales_pdf`, `board__board_undo`, `chat__chat_approvals_set`); the bridge judged that whole
/// name by rules written for the bare names, so every Ask tool of an app was left out of the list Claude Code gets (231 published, only the free ones and the PDF
/// tools came through). The rules now read the bare name.
#[test]
fn the_bridge_offers_the_asking_tools_of_an_app_under_the_brokers_name_and_still_withholds_what_stays_the_persons() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: true };
    for n in ["tales__tales_pdf", "tales__tales_library_list", "board__board_undo", "board__board_view_status", "chat__chat_approvals_set", "chat__chat_agent_set", "pdf__pdf_view_open", "dash__dash_boards", "settings__settings_theme_set", "notes__notes_add"] {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}: an Ask tool of an installed app");
    }
    // what stays the person's, also under the broker's name
    for n in ["store__store_install", "store__store_remove", "git__git_host_trust", "browser__browser_settings_set", "browser__browser_bookmark_add", "files__write_file", "vault__vault_get", "flow__flow_delete", "remote__remote_machine_remove"] {
        assert!(!super::bridge::offered(&d(n, Risk::Ask)), "{n}: withheld on purpose");
    }
    // the assistant's own browser tools are still offered through an app
    assert!(super::bridge::offered(&d("browser__browser_open", Risk::Ask)));
    // an MCP tool of the account keeps its own rule
    assert!(!super::bridge::offered(&d("mcp__srv__tool", Risk::Ask)));
}

/// KI-37500 / KI-36200: `chat__chat_approvals_set` is offered (it is how the Approvals chip is read and set) and asks on a card every time, also in session mode.
#[test]
fn a_brokered_ask_always_tool_is_listed_and_keeps_its_card_in_session_mode() {
    use crate::livemode::{LiveMode, Mode as Live};
    use super::bridge::handle;
    let mut b = bench(false);
    {
        let g = Arc::get_mut(&mut b.gate).unwrap();
        g.live = Some(LiveMode::new(Live::Auto));
        g.allow_auto = true;
    }
    let list = handle(&b.gate, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    let names: Vec<String> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert!(names.iter().any(|n| n == "tales__tales_pdf") && names.iter().any(|n| n == "chat__chat_approvals_set"), "{names:?}");
    let g = b.gate.clone();
    let h = std::thread::spawn(move || handle(&g, &json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "chat__chat_approvals_set", "arguments": {"mode": "session"}, "_meta": {"claudecode/toolUseId": "t0"}}})).unwrap());
    let (id, ..) = next_approval(&b);
    assert!(!b.stub.ran.lock().unwrap().iter().any(|c| c.starts_with("chat__chat_approvals_set")), "ran before the answer");
    b.dtx.send((id, Verdict::Deny)).unwrap();
    assert_eq!(h.join().unwrap()["result"]["isError"], true);
}

/// A tool chain whose list grows while the run goes on, like the core's: an app opened later publishes its tools to the broker after the run began.
#[derive(Default)]
struct Growing {
    more: Mutex<Vec<ToolDef>>,
    ran: Mutex<Vec<String>>,
}

impl Tools for Growing {
    fn defs(&self) -> Vec<ToolDef> {
        let mut d = vec![def("board_list", Risk::Safe)];
        d.extend(self.more.lock().unwrap().clone());
        d
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        self.ran.lock().unwrap().push(format!("{name} {args}"));
        Ok(format!("{name} ran"))
    }
    fn describe(&self, name: &str, _args: &Value) -> String {
        name.into()
    }
}

fn growing_gate(t: Arc<Growing>) -> (Arc<Gate>, Log) {
    let (etx, _rx) = channel();
    let (_dtx, drx) = channel();
    let log: Log = Default::default();
    let l2 = log.clone();
    let ws = tmp("growing");
    let gate = Arc::new(Gate::new(t, false, etx, Decisions::new(drx), Arc::new(Correlator::default()), Arc::new(AtomicBool::new(false)), Duration::from_secs(5), "Claude Code", Arc::new(move |k, d| l2.lock().unwrap().push(format!("{k} {d}"))), &ws, 12_000));
    (gate, log)
}

fn listed_names(gate: &Gate) -> Vec<String> {
    let list = super::bridge::handle(gate, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

/// KI-37500: the bridge listed the tools the chain had when the run STARTED (`Gate::new` kept them), so a session that began before an app's tools were published
/// (the app opened, the broker's list changed) never saw them, and a call to one was refused as "not available". The list and the lookup follow the chain.
#[test]
fn the_bridge_lists_and_accepts_a_tool_an_app_published_after_the_run_began() {
    let t = Arc::new(Growing::default());
    let (gate, log) = growing_gate(t.clone());
    assert!(!listed_names(&gate).iter().any(|n| n == "tales__tales_pdf"), "not published yet");
    t.more.lock().unwrap().push(def("tales__tales_pdf", Risk::Safe));
    assert!(listed_names(&gate).iter().any(|n| n == "tales__tales_pdf"), "a session that began before the app published its tools sees them on the next tools/list");
    let r = super::bridge::handle(&gate, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "tales__tales_pdf", "arguments": {}}})).unwrap();
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(!log.lock().unwrap().iter().any(|l| l.contains("not offered")), "{:?}", log.lock().unwrap());
    // and it goes away again when the app closes
    t.more.lock().unwrap().clear();
    assert!(!listed_names(&gate).iter().any(|n| n == "tales__tales_pdf"));
}

/// KI-37500: the MCP client is told when the list changes (`notifications/tools/list_changed`), once per change, and the server says it can.
#[test]
fn the_bridge_says_it_can_notify_and_notifies_once_per_change_of_the_list() {
    let t = Arc::new(Growing::default());
    let (gate, _log) = growing_gate(t.clone());
    let init = super::bridge::handle(&gate, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})).unwrap();
    assert_eq!(init["result"]["capabilities"]["tools"]["listChanged"], true, "{init}");
    let mut seen = super::bridge::tools_signature(&gate);
    assert!(super::bridge::list_changed(&gate, &mut seen).is_none(), "nothing changed");
    t.more.lock().unwrap().push(def("board__board_undo", Risk::Ask));
    let n = super::bridge::list_changed(&gate, &mut seen).expect("a notification for the new tool");
    assert_eq!(n["method"], "notifications/tools/list_changed");
    assert!(n.get("id").is_none(), "a notification has no id");
    assert!(super::bridge::list_changed(&gate, &mut seen).is_none(), "once per change");
}

/// KI-37500: what the bridge offers is written to the audit once at the start of a run, by app, with the names it withheld on purpose, so the device proof is a log line and not
/// a model's reading of hundreds of names.
#[test]
fn the_bridge_audits_what_it_offers_by_app_and_what_it_withholds() {
    let t = Arc::new(Growing::default());
    t.more.lock().unwrap().extend([def("tales__tales_pdf", Risk::Ask), def("tales__tales_show", Risk::Ask), def("chat__chat_approvals_set", Risk::Ask), def("store__store_install", Risk::Ask)]);
    let (gate, log) = growing_gate(t);
    let line = super::bridge::offer_summary(&gate);
    assert!(line.contains("tales 2") && line.contains("chat 1"), "{line}");
    assert!(line.contains("withheld: store__store_install"), "{line}");
    assert!(!line.contains("tales__tales_pdf"), "offered names are counted, not listed: {line}");
    let _ = log;
}

/// HP 2026-12-19 (the owner's RealTimeChat prompt through Claude Code): the in-cluster image build and the map port tools are Ask tools of
/// the account that no name or prefix of the bridge list held, so an outside agent could see `image_builder_status` (a read) but never
/// build the image or map the port. Each still asks on its own card every time; loading a key file stays the person's (Settings, Domains).
#[test]
fn the_bridge_offers_the_in_cluster_image_build_and_the_map_port_tools_with_their_cards() {
    use crate::agent::{Risk, ToolDef};
    let d = |n: &str, r: Risk| ToolDef { spec: ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }, risk: r, untrusted: false };
    for n in ["image_build", "image_builder_set", "domain_route_add", "domain_route_remove", "domain_cert_generate", "domains_listener_set"] {
        assert!(super::bridge::offered(&d(n, Risk::Ask)), "{n}: an Ask tool the external agent must be offered");
    }
    assert!(super::bridge::offered(&d("image_builder_status", Risk::Safe)) && super::bridge::offered(&d("domains_list", Risk::Safe)));
    for n in ["domain_cert_load", "vault_request"] {
        assert!(!super::bridge::offered(&d(n, Risk::Ask)), "{n}");
    }
}

#[test]
fn the_rules_of_a_bridged_agent_name_the_in_cluster_build_route_and_an_advisor_gets_none() {
    let r = super::run::rules("Claude Code", super::Mode::Bridged);
    for w in ["no docker, podman or buildah", "mcp__iyakki__image_build", "mcp__iyakki__k8s_apply", "NodePort", "PersistentVolumeClaim", "restart policy Always", "mcp__iyakki__domain_route_add"] {
        assert!(r.contains(w), "{w}");
    }
    assert!(!super::run::rules("Claude Code", super::Mode::Advisor).contains("image_build"));
    assert!(super::run::rules("GitHub Copilot", super::Mode::Bridged).contains("iyakki-image_build"));
}
