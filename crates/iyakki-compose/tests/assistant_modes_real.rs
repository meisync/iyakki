//! The chat approval mode and the agent switch over the real UI socket (F-SDK-7416): the real `AgentAssistant` over the machine's real services host
//! (`ServicesHost`), the real socket with its scopes, the reserved words of `set_context`. Rules checked: a mode that skips cards needs the person's-yes scope on
//! the connection, a word that is no mode is refused in words, the mode `kept` is kept for the person in the core's own data folder and is read back over the
//! socket by a new connection, going back to Ask first forgets it, another person is not touched, and every change is one audit line of names.
//! No model is reached: the cards and the model's turns are checked against the real model server in `iyakki-agent` (`embedassist_wire_tests`).
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::chat::{ChatBackend, Message};
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::embedassist::{AgentAssistant, ServicesHost};
use iyakki_agent::services::Services;
use iyakki_core_api::assistant::{AppToolSpec, Assistant, ContextItem, ContextKind, SessionSpec, ToolApproval, AGENT_ITEM, APPROVALS_ITEM};
use iyakki_core_api::{AuditSink, Core as _};
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::socketcore::SocketCore;

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct NoModel;
impl ChatBackend for NoModel {
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        Err("no model in this test".into())
    }
}

#[derive(Default)]
struct Lines(Mutex<Vec<String>>);
impl AuditSink for Lines {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push(format!("{user} {event} {detail}"));
    }
}

struct Machine {
    dir: PathBuf,
    data: PathBuf,
    sock_dir: PathBuf,
    audit: Arc<Lines>,
    core: Arc<iyakki_agent::contract_local::Core>,
    assistant: Arc<dyn Assistant>,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = std::fs::remove_dir_all(&self.sock_dir);
    }
}

fn machine(tag: &str) -> Machine {
    machine_with(tag, false)
}

/// `window`: the host is the Chat window's (`ChatWindowHost`, KI-3936) instead of the bare services host.
fn machine_with(tag: &str, window: bool) -> Machine {
    let d = iyakki_agent::testdir::short("iyakki-amod", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let audit = Arc::new(Lines::default());
    // every account here may use the agent (the role's own template); nobody else exists
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(|u: &str| (!u.is_empty()).then(|| Role::Admin.template()));
    let base = ServicesHost { services: svc.clone(), chat: Arc::new(NoModel), policy_of };
    let host: Arc<dyn iyakki_agent::embedassist::AssistantHost> = if window { iyakki_compose::chat_window_host_for_tests(base) } else { Arc::new(base) };
    let assistant: Arc<dyn Assistant> = Arc::new(AgentAssistant::new(host, audit.clone()));
    let sock_dir = PathBuf::from("/tmp").join(format!("iyk-amod-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&sock_dir);
    Machine { dir: d, data, sock_dir, audit, core, assistant }
}

fn serve(m: &Machine, scopes: &[&str], name: &str) -> (UiServer, SocketCore) {
    let cfg = UiSocketConfig { enabled: true, scopes: scopes.iter().map(|s| s.to_string()).collect(), account: "ann".into(), admin: false, rpc: false };
    let facets = Facets { assistant: Some(m.assistant.clone()), ..Facets::default() };
    let path = m.sock_dir.join(name);
    let server = start_with(&m.core, &cfg, "iyakki-test", &path, &facets).unwrap();
    let remote = SocketCore::new(Connection::unix(&path, Duration::from_secs(10)).unwrap());
    (server, remote)
}

fn item(name: &str, text: &str) -> ContextItem {
    ContextItem { kind: ContextKind::Other, name: name.into(), text: text.into() }
}

fn spec(conversation: &str) -> SessionSpec {
    SessionSpec {
        conversation: conversation.into(),
        title: "Chat".into(),
        tools: vec![AppToolSpec { name: "chat_approvals_set".into(), description: "Set the mode".into(), schema: "{\"type\":\"object\"}".into(), approval: ToolApproval::Ask }],
        ..Default::default()
    }
}

fn kept_file(m: &Machine) -> String {
    std::fs::read_to_string(m.data.join("assistant-approvals-kept")).unwrap_or_default()
}

#[test]
fn a_mode_that_skips_cards_needs_the_yes_scope_and_a_word_that_is_no_mode_is_refused_in_words() {
    let m = machine("scope");
    let (_s, remote) = serve(&m, &["assistant:use"], "a.sock");
    let a = remote.assistant();
    let sid = a.open("x", "chat", &spec("c1")).unwrap().id;
    a.set_context("x", &sid, &[item(APPROVALS_ITEM, "ask"), item(AGENT_ITEM, "off")]).unwrap();
    let e = a.set_context("x", &sid, &[item(APPROVALS_ITEM, "session")]).unwrap_err();
    assert!(e.contains("assistant:approve"), "{e}");
    let e = a.set_context("x", &sid, &[item(APPROVALS_ITEM, "kept")]).unwrap_err();
    assert!(e.contains("assistant:approve"), "{e}");
    assert!(a.open("x", "chat", &SessionSpec { context: vec![item(APPROVALS_ITEM, "session")], ..spec("c2") }).unwrap_err().contains("assistant:approve"));
    drop(remote);
    let (_s2, remote) = serve(&m, &["assistant:use", "assistant:approve"], "b.sock");
    let a = remote.assistant();
    let sid = a.open("x", "chat", &spec("c1")).unwrap().id;
    for bad in ["yes please", "auto", "SESSION", ""] {
        let e = a.set_context("x", &sid, &[item(APPROVALS_ITEM, bad)]).unwrap_err();
        assert!(e.contains("ask, session or kept"), "{bad:?}: {e}");
    }
    assert!(a.set_context("x", &sid, &[item(AGENT_ITEM, "maybe")]).unwrap_err().contains("on or off"));
    assert_eq!(kept_file(&m), "", "a refusal kept nothing");
    assert!(!a.approvals_kept("x"));
}

#[test]
fn the_kept_mode_is_kept_in_the_cores_data_read_back_by_a_new_connection_and_forgotten_by_ask_first_and_audited_by_names() {
    let m = machine("kept");
    {
        let (_s, remote) = serve(&m, &["assistant:use", "assistant:approve"], "a.sock");
        let a = remote.assistant();
        let sid = a.open("x", "chat", &spec("c1")).unwrap().id;
        assert!(!a.approvals_kept("x"));
        a.set_context("x", &sid, &[item(APPROVALS_ITEM, "kept")]).unwrap();
        assert!(a.approvals_kept("x"));
    }
    // the choice is in the core's own data folder (names only), not in the program
    assert_eq!(kept_file(&m).trim(), "ann");
    {
        // a new connection, a new conversation: the kept mode is the person's and is read back
        let (_s, remote) = serve(&m, &["assistant:use", "assistant:approve"], "b.sock");
        let a = remote.assistant();
        assert!(a.approvals_kept("x"));
        let sid = a.open("x", "chat", &spec("c2")).unwrap().id;
        // a mode for this session only forgets the kept one; so does Ask first
        a.set_context("x", &sid, &[item(APPROVALS_ITEM, "session")]).unwrap();
        assert!(!a.approvals_kept("x") && kept_file(&m).trim().is_empty());
        a.set_context("x", &sid, &[item(APPROVALS_ITEM, "kept")]).unwrap();
        a.set_context("x", &sid, &[item(APPROVALS_ITEM, "ask")]).unwrap();
        assert!(!a.approvals_kept("x") && kept_file(&m).trim().is_empty());
    }
    let log = m.audit.0.lock().unwrap().join("\n");
    for want in ["ann assistant.approvals chat kept", "ann assistant.approvals chat session", "ann assistant.approvals chat ask"] {
        assert!(log.contains(want), "{want} in {log}");
    }
    assert!(!log.contains("c1") || log.contains("assistant.open chat c1"), "only names: {log}");
}

#[test]
fn the_agent_switch_is_audited_and_another_person_is_not_touched() {
    let m = machine("agent");
    let (_s, remote) = serve(&m, &["assistant:use", "assistant:approve"], "a.sock");
    let a = remote.assistant();
    let sid = a.open("x", "chat", &spec("c1")).unwrap().id;
    a.set_context("x", &sid, &[item(AGENT_ITEM, "off")]).unwrap();
    a.set_context("x", &sid, &[item(AGENT_ITEM, "off")]).unwrap();
    a.set_context("x", &sid, &[item(AGENT_ITEM, "on")]).unwrap();
    let lines: Vec<String> = m.audit.0.lock().unwrap().iter().filter(|l| l.contains("assistant.agent")).cloned().collect();
    assert_eq!(lines, ["ann assistant.agent chat off", "ann assistant.agent chat on"], "one line a change, none for the same word again");
    // the kept mode of one person is not another person's (asked of the core directly, as the other account)
    a.set_context("x", &sid, &[item(APPROVALS_ITEM, "kept")]).unwrap();
    assert!(m.assistant.approvals_kept("ann") && !m.assistant.approvals_kept("bob"));
}

/// KI-3936 (red first: with the window host the kept mode was never stored, `approvals_kept` stayed false and the file stayed empty). The Chat window's host
/// hands the kept approval mode to the services host: set over the real socket, kept in the data folder, read back by a new connection.
#[test]
fn the_chat_window_host_keeps_the_kept_mode_and_a_new_connection_reads_it_back() {
    let m = machine_with("window-kept", true);
    {
        let (_s, remote) = serve(&m, &["assistant:use", "assistant:approve"], "a.sock");
        let a = remote.assistant();
        let sid = a.open("x", "chat", &spec("c1")).unwrap().id;
        assert!(!a.approvals_kept("x"));
        a.set_context("x", &sid, &[item(APPROVALS_ITEM, "kept")]).unwrap();
        assert!(a.approvals_kept("x"));
    }
    assert_eq!(kept_file(&m).trim(), "ann", "stored in the core's data folder");
    let (_s, remote) = serve(&m, &["assistant:use", "assistant:approve"], "b.sock");
    assert!(remote.assistant().approvals_kept("x"), "a new connection reads Kept back");
}

// F-SDK-7501 (written before the host hooks): a card that waits for the person's yes is ONE keyed line in their inbox (so it is in the notification count and
// a tap leads to the app that asked), through the bare services host and through the Chat window's host; asking again does not add a second line, and clearing
// the card takes the line away. Another person's inbox is untouched.
#[test]
fn a_waiting_card_is_one_line_in_the_persons_inbox_through_both_hosts_and_goes_when_it_is_cleared() {
    for window in [false, true] {
        let d = iyakki_agent::testdir::short("iyakki-acard", if window { "w" } else { "b" });
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(|u: &str| (!u.is_empty()).then(|| Role::Admin.template()));
        let base = ServicesHost { services: svc.clone(), chat: Arc::new(NoModel), policy_of };
        let host: Arc<dyn iyakki_agent::embedassist::AssistantHost> = if window { iyakki_compose::chat_window_host_for_tests(base) } else { Arc::new(base) };
        host.card_waiting("ann", "chat", "as-1", "c1", "add_note: add a note\u{7} to Shopping");
        host.card_waiting("ann", "chat", "as-1", "c1", "add_note: add a note\u{7} to Shopping");
        let list = svc.inbox.list("ann");
        assert_eq!(list.len(), 1, "window={window}: asked twice, one line: {list:?}");
        let n = &list[0];
        assert!(n.title.starts_with("Waiting for your yes: add_note: add a note") && !n.title.contains('\u{7}') && !n.read, "{n:?}");
        assert_eq!(n.link.as_ref().map(|l| l.app.as_str()), Some("chat"), "a tap leads to the app that asked");
        assert!(svc.inbox.list("bob").is_empty(), "another person's inbox is untouched");
        host.card_cleared("ann", "as-1", "c2");
        assert_eq!(svc.inbox.list("ann").len(), 1, "another card's clearing leaves this one");
        host.card_cleared("ann", "as-1", "c1");
        assert!(svc.inbox.list("ann").is_empty(), "window={window}: answered, so the line is gone");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// F-SDK-8600 (test first; red: `keep_chat` of the window host kept nothing): a chat kept through either host is one private file of that person, read back
/// by a new host over the same data folder (an in-place restart), and nothing of it is another person's, another app's or another conversation's. A name that
/// is not a plain account name is refused and never becomes a path.
#[test]
fn a_kept_chat_is_one_private_file_per_person_read_back_by_a_new_host_through_both_hosts() {
    use iyakki_agent::embedassist::{AssistantHost, KeptChat};
    use iyakki_core_api::assistant::{HistoryEntry, HistoryRole};
    for window in [false, true] {
        let d = iyakki_agent::testdir::short("iyakki-akeep", if window { "w" } else { "b" });
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let make = || {
            let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
            let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(|u: &str| (!u.is_empty()).then(|| Role::Admin.template()));
            let base = ServicesHost { services: svc, chat: Arc::new(NoModel), policy_of };
            let host: Arc<dyn AssistantHost> = if window { iyakki_compose::chat_window_host_for_tests(base) } else { Arc::new(base) };
            host
        };
        let host = make();
        let chat = KeptChat { shown: vec![HistoryEntry { role: HistoryRole::User, text: "hello".into() }, HistoryEntry { role: HistoryRole::Assistant, text: "hi".into() }], model: Some("default".into()), ..Default::default() };
        host.keep_chat("ann", "chat", "c1", &chat).unwrap();
        // a new host over the same folder (the core restarted in place) reads it back
        let again = make();
        assert_eq!(again.kept_chat("ann", "chat", "c1"), Some(chat.clone()), "window={window}");
        assert_eq!(again.kept_chat("bob", "chat", "c1"), None, "another person's");
        assert_eq!(again.kept_chat("ann", "other", "c1"), None, "another app's");
        assert_eq!(again.kept_chat("ann", "chat", "c2"), None, "another conversation's");
        // one private file, under the person's own folder
        let dir = d.join("svc").join("assistant-chats").join("ann");
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(files.len(), 1, "{files:?}");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&files[0]).unwrap().permissions().mode() & 0o777, 0o600);
        // a name that could climb out of the folder is refused, and a broken file reads as no chat
        assert!(host.keep_chat("../evil", "chat", "c1", &chat).is_err());
        assert!(!d.join("svc").join("evil").exists());
        std::fs::write(&files[0], "{ not json").unwrap();
        assert_eq!(make().kept_chat("ann", "chat", "c1"), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}

const PICFWD_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"30\"><rect width=\"40\" height=\"30\" fill=\"#c33\"/></svg>";

// Lane picfwd: the whole ask at the level of the Chat tile: `assistant.picture` over the real socket with the window host yields a Ready picture and the audit lines
// `local asked`, `local drawing.svg WxH`.
#[test]
fn a_local_picture_asked_over_the_socket_with_the_window_host_is_ready_and_logged() {
    use iyakki_core_api::assistant::AnswerPicture as A;
    let m = machine_with("pfsock", true);
    let folder = m.data.join("assistant-work").join("x").join("chat");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("drawing.svg");
    std::fs::write(&file, PICFWD_SVG).unwrap();
    let (_server, remote) = serve(&m, &["assistant:use"], "pf.sock");
    let a = remote.assistant();
    let info = a.open("x", "chat", &spec("chat-1")).expect("a session");
    let size = std::sync::Mutex::new((0u32, 0u32));
    match a.picture("x", &info.id, file.to_str().unwrap()) {
        A::Ready { width, height, rgba } => {
            // the drawing is rasterised by the core (here 4 times its 40x30): a real picture of the same shape, one RGBA pixel each
            assert!(width >= 40 && height >= 30 && width * 30 == height * 40, "{width}x{height}");
            assert_eq!(rgba.len(), (width * height * 4) as usize);
            *size.lock().unwrap() = (width, height);
        }
        other => panic!("not a ready picture: {other:?}"),
    }
    let lines = m.audit.0.lock().unwrap().clone();
    assert!(lines.iter().any(|l| l.contains("assistant.picture") && l.contains("local asked drawing.svg")), "{lines:?}");
    let (w, h) = *size.lock().unwrap();
    assert!(lines.iter().any(|l| l.contains(&format!("local drawing.svg {w}x{h}"))), "{lines:?}");
}
