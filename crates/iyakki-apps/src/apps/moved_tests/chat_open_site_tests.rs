// KI-48266: `open_site` and the voice request "Hello, open the browser and play YouTube Tamil". Written before the tool (red), then the tool (green).
use iyakki_chatrun::apps::chat_open_site::*;
use iyakki_chatrun::apps::chat_settings::Env;
use iyakki_shared::agent::Risk;
use serde_json::json;
use std::sync::{Arc, Mutex};

struct Rig {
    tool: iyakki_shared::settingstools::Entry,
    opened: Arc<Mutex<Vec<String>>>,
    log: Arc<Mutex<Vec<String>>>,
}

fn env_of(dir: std::path::PathBuf, log: Arc<Mutex<Vec<String>>>) -> Env {
    let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    Env { dir, user: "ann".into(), admin: false, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, b| log.lock().unwrap().push(format!("{a} {b}"))) }
}

fn rig(tag: &str, allowed: bool) -> Rig {
    let dir = crate::apps::tests::temp_dir(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let opened: Arc<Mutex<Vec<String>>> = Arc::default();
    let o2 = opened.clone();
    let desk = Desk { browser_allowed: allowed, open: Arc::new(move |u| { o2.lock().unwrap().push(u.to_string()); Ok(format!("The Browser is in front on {}.", host_of(u))) }) };
    Rig { tool: entries_with(&env_of(dir, log.clone()), desk).remove(0), opened, log }
}

#[test]
fn the_tool_asks_first_builds_the_youtube_search_address_and_audits_the_site_not_the_words() {
    let r = rig("opensite-a", true);
    assert_eq!((r.tool.name, r.tool.risk), ("open_site", Risk::Ask));
    assert_eq!((r.tool.describe)(&json!({"site": "YouTube", "search": "Tamil songs"})), "Open www.youtube.com in the Browser?");
    assert!(r.opened.lock().unwrap().is_empty(), "the card opens nothing");
    (r.tool.call)(&json!({"site": "youtube", "search": "Tamil songs & more"})).unwrap();
    assert_eq!(*r.opened.lock().unwrap(), vec!["https://www.youtube.com/results?search_query=Tamil+songs+%26+more"]);
    let log = r.log.lock().unwrap().clone();
    assert_eq!(log, vec!["site.open www.youtube.com"], "{log:?}");
    assert!(iyakki_chatrun::apps::chat_settings::prompt_rules(false).contains("open_site"));
}

#[test]
fn only_https_and_http_addresses_and_known_sites_are_opened_and_a_refusal_comes_before_the_card() {
    let r = rig("opensite-b", true);
    for bad in [json!({"url": "javascript:alert(1)"}), json!({"url": "file:///etc/passwd"}), json!({"url": "https://user@evil.org/"}), json!({"url": "https://a b.org"}), json!({"site": "nowhere", "search": "x"}), json!({}), json!({"site": "youtube"})] {
        assert!(r.tool.refusal.as_ref().unwrap()(&bad).is_some(), "{bad}");
        assert!((r.tool.call)(&bad).is_err(), "{bad}");
    }
    assert!(r.opened.lock().unwrap().is_empty() && r.log.lock().unwrap().is_empty());
    (r.tool.call)(&json!({"url": "https://example.org/a?b=c"})).unwrap();
    assert_eq!(*r.opened.lock().unwrap(), vec!["https://example.org/a?b=c"]);
}

#[test]
fn an_account_without_the_browser_gets_a_refusal_in_words() {
    let r = rig("opensite-c", false);
    let why = r.tool.refusal.as_ref().unwrap()(&json!({"site": "youtube", "search": "x"})).unwrap();
    assert!(why.contains("Browser"), "{why}");
    assert!((r.tool.call)(&json!({"site": "youtube", "search": "x"})).is_err() && r.opened.lock().unwrap().is_empty());
}

// ---- the voice request, end to end: transcript -> model call -> card -> yes -> browser navigation request ----

struct Script(Mutex<Vec<iyakki_shared::chat::ModelTurn>>, Mutex<Vec<usize>>);
impl iyakki_shared::chat::ChatBackend for Script {
    fn provider_name(&self) -> String {
        "lemonade-local".into()
    }
    fn complete(&self, _: &[iyakki_shared::chat::Message]) -> Result<String, String> {
        Err("no plain call".into())
    }
    fn complete_tools(&self, h: &[iyakki_shared::chat::Message], t: &[iyakki_shared::chat::ToolSpec]) -> Result<iyakki_shared::chat::ModelTurn, String> {
        self.1.lock().unwrap().push(t.len());
        assert!(t.iter().any(|s| s.name == "open_site"), "the voice request offers open_site: {:?}", t.iter().map(|s| &s.name).collect::<Vec<_>>());
        assert!(h.iter().any(|m| m.content.contains("open the browser and play YouTube Tamil")), "the transcript reaches the model");
        let mut v = self.0.lock().unwrap();
        Ok(if v.is_empty() { iyakki_shared::chat::ModelTurn { text: "Done.".into(), calls: vec![] } } else { v.remove(0) })
    }
}

#[test]
fn a_spoken_open_the_browser_and_play_youtube_tamil_ends_in_a_browser_request_for_a_youtube_search_after_the_card_is_answered() {
    use iyakki_agent::voiceassist::{AgentEvent, AgentPort};
    // the core registers what the built-in apps declare at start-up: open_site is then an always-offered tool
    assert!(iyakki_chatrun::apps::toolreg_builtin::register().is_empty());
    let r = rig("opensite-e2e", true);
    let tools: Arc<dyn iyakki_shared::agent::Tools> = Arc::new(iyakki_shared::settingstools::SettingsTools::new(Arc::new(EmptyTools), false, vec![r.tool]));
    let turn = iyakki_shared::chat::ModelTurn { text: String::new(), calls: vec![iyakki_shared::chat::ToolCall { id: "c1".into(), name: "open_site".into(), args: json!({"site": "youtube", "search": "Tamil songs"}) }] };
    let backend = Arc::new(Script(Mutex::new(vec![turn]), Mutex::default()));
    let (b2, t2) = (backend.clone(), tools.clone());
    let start: iyakki_agent::voiceassist_ports::StartRun = Box::new(move |history| {
        let history = iyakki_agent::voicefit::fit_history(history, 6000);
        iyakki_agent::agent::start_with(b2.clone(), t2.clone(), history, iyakki_shared::agent::RunLimits::default(), iyakki_agent::voicefit::voice_assist())
    });
    let mut agent = iyakki_agent::voiceassist_ports::RunAgent::new("You are IYAKKI.", start);
    agent.ask("Hello, open the browser and play YouTube Tamil");
    let t0 = std::time::Instant::now();
    let mut approval = None;
    let mut fin = None;
    while t0.elapsed().as_secs() < 20 && fin.is_none() {
        match agent.poll() {
            Some(AgentEvent::Approval { id, name, summary }) => {
                assert_eq!(name, "open_site");
                assert!(summary.contains("youtube"), "the card says where: {summary}");
                assert!(r.opened.lock().unwrap().is_empty(), "nothing opens before the answer");
                approval = Some(id.clone());
                agent.decide(&id, true);
            }
            Some(AgentEvent::Final(t)) => fin = Some(t),
            Some(AgentEvent::Failed(e)) => panic!("failed: {e}"),
            Some(_) => {}
            None => std::thread::yield_now(),
        }
    }
    assert!(approval.is_some() && fin.is_some(), "approval {approval:?}, final {fin:?}");
    assert_eq!(*r.opened.lock().unwrap(), vec!["https://www.youtube.com/results?search_query=Tamil+songs"]);
}

struct EmptyTools;
impl iyakki_shared::agent::Tools for EmptyTools {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![]
    }
    fn call(&self, n: &str, _: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {n}"))
    }
    fn describe(&self, n: &str, _: &serde_json::Value) -> String {
        n.into()
    }
}
