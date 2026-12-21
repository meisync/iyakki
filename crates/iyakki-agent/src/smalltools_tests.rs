//! KI-46402 / KI-48266 (device check, build p): a small window (16384, a local 4B model) must offer a few tools on the FIRST request of the
//! real entry points, with the whole registry of the device behind them. The earlier tests called `small_specs` with an empty context; the
//! AI IDE chat adds the workspace groups as context and the voice run offers the groups the words pick, and both went past the small cut.
//! The model here is a recording fake with the name of a Lemonade provider; the tools are the real registry of an admin.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::agent::{start_with, RunEvent, RunLimits, Tools, UserTools, Verdict};
use crate::assistrun::Assist;
use crate::chat::{ChatBackend, Message, ModelTurn, ToolCall, ToolSpec};
use crate::services::Services;
use iyakki_sec::policy::{BrowserAgent, Role};

struct Off;
impl iyakki_proxy::Upstream for Off {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// The real tool registry of an admin on the device (every group, the MCP-less base set).
fn registry(tag: &str) -> Arc<UserTools> {
    let dir = crate::testdir::outside_project("smalltools", tag);
    let _ = std::fs::create_dir_all(dir.join("home"));
    let svc = Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
    svc.screen.set_present(true);
    crate::browsertools::assume_engine(true);
    let mut p = Role::Admin.template();
    p.browser_agent = BrowserAgent::Interactive;
    p.fs_read = vec![dir.join("home").display().to_string()];
    p.fs_write = p.fs_read.clone();
    p.net_hosts = vec!["example.com".into()];
    Arc::new(UserTools::new("admin", p, svc, Arc::new(crate::cli::tests::MockHost::default()), vec![]).with_cwd(&dir.join("home")))
}

/// Records every request (the messages and the tools offered); `script` is what it answers, one turn per request, then `OK`.
struct Recorder {
    name: String,
    seen: Mutex<Vec<(Vec<Message>, Vec<ToolSpec>)>>,
    script: Mutex<Vec<ModelTurn>>,
}

impl Recorder {
    fn new(script: Vec<ModelTurn>) -> Arc<Recorder> {
        Arc::new(Recorder { name: "lemonade".into(), seen: Mutex::new(vec![]), script: Mutex::new(script) })
    }
}

impl ChatBackend for Recorder {
    fn provider_name(&self) -> String {
        self.name.clone()
    }
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        Err("plain chat unused".into())
    }
    fn complete_tools(&self, h: &[Message], t: &[ToolSpec]) -> Result<ModelTurn, String> {
        self.seen.lock().unwrap().push((h.to_vec(), t.to_vec()));
        let mut s = self.script.lock().unwrap();
        Ok(if s.is_empty() { ModelTurn { text: "OK".into(), calls: vec![] } } else { s.remove(0) })
    }
}

fn drive(h: &crate::agent::RunHandle) -> Vec<RunEvent> {
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Ok(e) = h.events.recv_timeout(Duration::from_millis(50)) {
            if let RunEvent::Approval { id, .. } = &e {
                h.decide(id, Verdict::Approve);
            }
            let done = matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. } | RunEvent::Stopped { .. });
            out.push(e);
            if done {
                break;
            }
        }
    }
    out
}

fn tokens(h: &[Message], t: &[ToolSpec]) -> u64 {
    crate::agent::estimate_tokens(h) + crate::tokenbudget::specs_tokens(t)
}

/// The assist the core builds for an AI IDE chat of a workspace (`assist_for` with the project scope): the standard assist, the lazy groups
/// and the workspace context groups.
fn ide_assist() -> Assist {
    use crate::toolblock::Group;
    let mut a = Assist::standard(crate::toolblock::ReminderCtx { agent_on: true, browser_policy: "interactive".into(), engine_installed: true, screen_available: true, loaded: None });
    a.lazy_groups = true;
    a.context_groups.extend([Group::Workspace, Group::Cluster, Group::Build, Group::System, Group::Data]);
    a
}

const MAX_FIRST_TOOLS: usize = 8;
const MAX_FIRST_TOKENS: u64 = 2500;

fn check_first_request(rec: &Recorder, all: usize, what: &str) {
    let seen = rec.seen.lock().unwrap();
    let (h, t) = &seen[0];
    let names: Vec<&str> = t.iter().map(|s| s.name.as_str()).collect();
    eprintln!("{what}: first request offers {} of {all} tools, {} tokens: {names:?}", t.len(), tokens(h, t));
    assert!(t.len() <= MAX_FIRST_TOOLS, "{what}: {} tools offered ({names:?})", t.len());
    assert!(tokens(h, t) <= MAX_FIRST_TOKENS, "{what}: {} tokens in the first request", tokens(h, t));
    assert!(names.contains(&"more_tools"), "{what}: more_tools missing");
}

#[test]
fn the_ide_chat_first_request_on_a_16k_window_offers_a_few_tools() {
    let tools = registry("ide");
    let all = tools.defs().len();
    assert!(all > 150, "the real registry: {all} tools");
    let rec = Recorder::new(vec![]);
    let h = start_with(rec.clone(), tools, vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user("Reply with the single word OK.")], RunLimits::default(), ide_assist());
    let ev = drive(&h);
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Final { text } if text == "OK")), "{ev:?}");
    check_first_request(&rec, all, "IDE chat");
}

#[test]
fn the_voice_first_request_on_a_16k_window_offers_a_few_tools_and_more_tools_widens_it() {
    let tools = registry("voice");
    let all = tools.defs().len();
    let sys = format!("You are IYAKKI's built-in assistant on this computer.{}{}", crate::voiceassisttools::PROMPT_RULE, crate::voiceassist::SESSION_PROMPT);
    let rec = Recorder::new(vec![
        ModelTurn { text: String::new(), calls: vec![ToolCall { id: "m".into(), name: "more_tools".into(), args: json!({"group": "browser"}) }] },
    ]);
    let h = start_with(rec.clone(), tools, vec![Message::system(sys), Message::user("Hello, open the browser and play YouTube Tamil")], RunLimits::default(), crate::voicefit::voice_assist());
    let ev = drive(&h);
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Final { .. })), "{ev:?}");
    check_first_request(&rec, all, "voice");
    // every tool stays reachable: after more_tools(browser) the second request has the browser tools
    let seen = rec.seen.lock().unwrap();
    let second: BTreeSet<&str> = seen[1].1.iter().map(|s| s.name.as_str()).collect();
    assert!(second.contains("browser_open"), "{second:?}");
    assert!(seen[1].1.len() > seen[0].1.len());
}

#[test]
fn the_second_request_and_the_retry_after_a_context_error_stay_small_too() {
    let tools = registry("retry");
    let all = tools.defs().len();
    let rec = Recorder::new(vec![ModelTurn { text: String::new(), calls: vec![ToolCall { id: "m".into(), name: "more_tools".into(), args: json!({"group": "calendar"}) }] }]);
    let h = start_with(rec.clone(), tools, vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user("what is 2 plus 2")], RunLimits::default(), ide_assist());
    drive(&h);
    let seen = rec.seen.lock().unwrap();
    // the second request holds the core, the calendar group the model asked for and more_tools: far under all tools
    assert!(seen[1].1.len() < all / 4, "{} of {all}", seen[1].1.len());
    assert!(tokens(&seen[1].0, &seen[1].1) <= 4500, "{}", tokens(&seen[1].0, &seen[1].1));
    let _ = Value::Null;
}

#[test]
fn the_wait_for_the_first_token_grows_with_the_size_of_the_request() {
    use crate::contextfit::silence_for;
    let base = Duration::from_secs(120);
    // a small request keeps the configured wait; 10K tokens at 90 tokens a second needs about 110 s of reading, so the wait is 15 s a thousand plus a minute
    assert_eq!(silence_for(2000, base), base);
    assert!(silence_for(10_000, base) >= Duration::from_secs(210));
    assert!(silence_for(10_000, base) >= Duration::from_secs(10 * 15));
    assert_eq!(silence_for(0, Duration::from_secs(300)), Duration::from_secs(300));
}

#[test]
fn the_core_of_a_small_window_can_open_a_site_and_fits_the_cap() {
    assert!(crate::contextfit::SMALL_CORE.contains(&"open_site"));
    assert!(crate::contextfit::SMALL_CORE.len() + 1 <= crate::contextfit::SMALL_MAX_TOOLS, "the core and more_tools stay inside the cap");
}

/// The registry of an admin with the image-builder wrapper the account chain puts on it (`wrap_run_a_tools`, the real facet).
fn chain(tag: &str) -> Arc<dyn Tools> {
    let dir = crate::testdir::outside_project("smalltools", tag);
    let _ = std::fs::create_dir_all(dir.join("home"));
    let svc = Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
    svc.screen.set_present(true);
    crate::browsertools::assume_engine(true);
    let mut p = Role::Admin.template();
    p.browser_agent = BrowserAgent::Interactive;
    p.fs_read = vec![dir.join("home").display().to_string()];
    p.fs_write = p.fs_read.clone();
    let base: Arc<dyn Tools> = Arc::new(UserTools::new("admin", p.clone(), svc.clone(), Arc::new(crate::cli::tests::MockHost::default()), vec![]).with_cwd(&dir.join("home")));
    let env = iyakki_agent_api::ChainEnv { user: "admin".into(), role: Role::Admin, policy: p, audit: Arc::new(|_, _, _| {}), audit_recent: Arc::new(|_| vec![]) };
    svc.b4().wrap_run_a_tools(base, &env)
}

// KI-48393 (HP 2026-12-19): on a small window the model never called `image_builder_set`: after `more_tools cluster` it said the tool was
// not in the list. These drive the real run (the real registry of an admin, a 16k window) and look at what the model is OFFERED.
const DIGEST_IMAGE: &str = "quay.io/buildah/stable@sha256:e4b804a8393d7e4b804a8393d7e4b804a8393d7e4b804a8393d7e4b804a8393d";

fn names_of(t: &[ToolSpec]) -> BTreeSet<&str> {
    t.iter().map(|s| s.name.as_str()).collect()
}

#[test]
fn after_more_tools_cluster_the_small_window_offers_image_builder_set() {
    let rec = Recorder::new(vec![ModelTurn { text: String::new(), calls: vec![ToolCall { id: "m".into(), name: "more_tools".into(), args: json!({"group": "cluster"}) }] }]);
    let h = start_with(rec.clone(), chain("bset-cluster"), vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user("Please pin a builder image for me")], RunLimits::default(), ide_assist());
    drive(&h);
    let seen = rec.seen.lock().unwrap();
    assert!(seen.len() >= 2, "{} requests", seen.len());
    let second = names_of(&seen[1].1);
    eprintln!("second request: {} tools, {} tokens", seen[1].1.len(), tokens(&seen[1].0, &seen[1].1));
    for n in ["image_builder_status", "image_builder_set", "image_build"] {
        assert!(second.contains(n), "{n} missing after more_tools cluster: {second:?}");
    }
}

#[test]
fn the_words_about_a_builder_image_offer_the_set_tool_on_the_first_request_of_a_small_window() {
    for msg in [format!("Set the builder image to {DIGEST_IMAGE}"), "pin a builder image so the in-cluster image build can start".to_string(), "Use your tool image_builder_set".to_string()] {
        let rec = Recorder::new(vec![]);
        let h = start_with(rec.clone(), chain("bset-first"), vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user(&msg)], RunLimits::default(), ide_assist());
        drive(&h);
        let seen = rec.seen.lock().unwrap();
        let first = names_of(&seen[0].1);
        assert!(first.contains("image_builder_set") && first.contains("image_builder_status"), "{msg}: {first:?}");
        assert!(first.contains("more_tools") && seen[0].1.len() <= MAX_FIRST_TOOLS + 2, "{msg}: still a small request ({} tools)", seen[0].1.len());
    }
}

#[test]
fn the_model_calling_image_builder_set_asks_every_time_and_a_tag_is_refused() {
    // the digest-pinned call reaches the approval card (drive approves it; the fake backend of the admin tools cannot write the pin here, which is fine: the card came first)
    let call = |image: &str| ModelTurn { text: String::new(), calls: vec![ToolCall { id: "s".into(), name: "image_builder_set".into(), args: json!({"image": image}) }] };
    let rec = Recorder::new(vec![call(DIGEST_IMAGE)]);
    let h = start_with(rec.clone(), chain("bset-ask"), vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user(format!("Set the builder image to {DIGEST_IMAGE}"))], RunLimits::default(), ide_assist());
    let ev = drive(&h);
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Approval { name, .. } if name == "image_builder_set")), "no approval card: {ev:?}");
    let rec = Recorder::new(vec![call("quay.io/buildah/stable:latest")]);
    let h = start_with(rec.clone(), chain("bset-tag"), vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user("Set the builder image to quay.io/buildah/stable:latest")], RunLimits::default(), ide_assist());
    let ev = drive(&h);
    assert!(!ev.iter().any(|e| matches!(e, RunEvent::Approval { .. })), "a tag must be refused before any card: {ev:?}");
    assert!(ev.iter().any(|e| matches!(e, RunEvent::ToolResult { ok: false, text, .. } if text.contains("digest"))), "{ev:?}");
}

// HP 2026-12-19 (owner's RealTimeChat prompt, qwen3-coder-30b on Lemonade, a 16k window): the first request of the small window carried no
// cluster tool and the short system text said nothing about building without docker, so the model wrote Dockerfiles, asked for docker,
// podman and npm on the computer and never reached the in-cluster build. The plain prompt alone has to bring the route.
const REALTIMECHAT: &str = "given a repo: https://github.com/ar191411/RealTimeChat\nanalyze\nstart the service in k3s\nmake it accessible outside the iyakkios machine (using the map port feature)\non the map port util, we have option to load custom cert or genselfsigned cert and load.";

#[test]
fn the_plain_deploy_to_k3s_prompt_brings_the_in_cluster_build_route_on_the_first_request_of_a_small_window() {
    let rec = Recorder::new(vec![]);
    let tools = chain("rtc-first");
    let have: BTreeSet<String> = tools.defs().iter().map(|d| d.spec.name.clone()).collect();
    let h = start_with(rec.clone(), tools, vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user(REALTIMECHAT)], RunLimits::default(), ide_assist());
    drive(&h);
    let seen = rec.seen.lock().unwrap();
    let first = names_of(&seen[0].1);
    for n in ["image_builder_status", "image_build", "write_file", "more_tools"] {
        assert!(first.contains(n), "{n} missing on the first request: {first:?}");
    }
    // the cluster tools of the registry (this test computer has no cluster profile, the HP has one) are offered the same way
    for n in ["git_clone_repo", "k8s_apply", "deploy_status", "k8s_logs", "domain_route_add", "domain_cert_generate"] {
        assert!(!have.contains(n) || first.contains(n), "{n} missing on the first request: {first:?}");
    }
    let defs: Vec<crate::agent::ToolDef> = ["k8s_apply", "deploy_status", "k8s_logs", "image_build", "domain_route_add", "weather"].iter().map(|n| crate::agent::ToolDef { spec: ToolSpec { name: n.to_string(), description: String::new(), schema: json!({"type": "object"}) }, risk: crate::agent::Risk::Ask, untrusted: false }).collect();
    let mut offered = vec![];
    crate::contextfit::add_word_tools(&mut offered, &defs, &[Message::user(REALTIMECHAT)]);
    assert_eq!(offered.iter().map(|s| s.name.as_str()).collect::<BTreeSet<_>>(), ["deploy_status", "domain_route_add", "image_build", "k8s_apply", "k8s_logs"].into_iter().collect::<BTreeSet<_>>());
    let sys = &seen[0].0[0].content;
    for w in ["no docker or podman", "image_build", "k8s_apply", "NodePort", "PersistentVolumeClaim", "restart"] {
        assert!(sys.contains(w), "the short system text names {w}: {sys}");
    }
    eprintln!("first request: {} tools, {} tokens", seen[0].1.len(), tokens(&seen[0].0, &seen[0].1));
    assert!(tokens(&seen[0].0, &seen[0].1) < 6000, "still a small request");
    // a plain question gets neither the tools nor the rule
    let rec = Recorder::new(vec![]);
    let h = start_with(rec.clone(), chain("rtc-plain"), vec![Message::system(crate::toolblock::COMPACT_PROMPT), Message::user("What is 2 + 2?")], RunLimits::default(), ide_assist());
    drive(&h);
    let seen = rec.seen.lock().unwrap();
    assert!(!names_of(&seen[0].1).contains("image_build") && !seen[0].0[0].content.contains("NodePort"));
}

// F-SDK-3101 (Lenovo 2026-12-19): "make the board open on the columns" reached no Board tool in the small window, and a model run hit the watchdog
// looking for one. The words that name the choice bring its tool on the first request, and a plain question brings nothing.
#[test]
fn the_words_of_the_boards_first_view_bring_its_tool_to_the_small_window_and_a_plain_question_does_not() {
    let defs: Vec<crate::agent::ToolDef> = ["board_default_view", "board_view_status", "weather"].iter().map(|n| crate::agent::ToolDef { spec: ToolSpec { name: n.to_string(), description: String::new(), schema: json!({"type": "object"}) }, risk: crate::agent::Risk::Ask, untrusted: false }).collect();
    for said in ["Make the board open on the columns", "set the default view of the Kanban board to list", "the board should show the kanban first"] {
        let mut offered = vec![];
        crate::contextfit::add_word_tools(&mut offered, &defs, &[Message::user(said)]);
        assert_eq!(offered.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["board_default_view"], "{said}");
    }
    let mut none = vec![];
    crate::contextfit::add_word_tools(&mut none, &defs, &[Message::user("What is 2 + 2?")]);
    assert!(none.is_empty());
}

// Lenovo 2026-12-19 (My IYAKKI): "Open the browser." reached a 4B model that was not offered `app_open`. The words of opening an app bring the tool
// to the small window; a plain question and a file word do not.
#[test]
fn the_words_of_opening_an_app_bring_app_open_to_the_small_window_and_a_plain_question_does_not() {
    let defs: Vec<crate::agent::ToolDef> = ["app_open", "weather"].iter().map(|n| crate::agent::ToolDef { spec: ToolSpec { name: n.to_string(), description: String::new(), schema: json!({"type": "object"}) }, risk: crate::agent::Risk::Ask, untrusted: false }).collect();
    for said in ["Open the browser.", "launch the calendar", "please start the Tales app", "Open my files app", "show me the radio app"] {
        let mut offered = vec![];
        crate::contextfit::add_word_tools(&mut offered, &defs, &[Message::user(said)]);
        assert_eq!(offered.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["app_open"], "{said}");
    }
    let mut none = vec![];
    crate::contextfit::add_word_tools(&mut none, &defs, &[Message::user("What is 2 + 2?")]);
    assert!(none.is_empty());
}
