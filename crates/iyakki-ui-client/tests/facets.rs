//! The assistant and camera facets over a real loopback socket (F-SDK-85, F-SDK-166): `SocketCore` against the reference server serving the
//! core fakes. What is checked: the whole turn of the assistant with its approvals, events pushed instead of polled, the scopes that gate a
//! yes, a connection reaching only what it opened, and a camera picture cut into chunks and put back together.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use iyakki_core_api::assistant::{AppToolSpec, AssistEvent, SessionSpec, ToolApproval};
use iyakki_core_api::cameras::{FrameFormat, ViewPhase, ViewSpec};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::Core;
use iyakki_core_fake::{FakeAssistant, FakeCam, FakeCameras, FakeTurn};
use iyakki_ui_client::client::{Connection, Remote};
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::socketcore::SocketCore;
use iyakki_ui_client::*;

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    assistant: Arc<FakeAssistant>,
    cameras: Arc<FakeCameras>,
}

fn machine(scopes: &[&str], with_domains: bool) -> Machine {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let (assistant, cameras) = (Arc::new(FakeAssistant::new()), Arc::new(FakeCameras::new()));
    let (s2, a2, c2) = (stop.clone(), assistant.clone(), cameras.clone());
    let scopes: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
    let thread = std::thread::spawn(move || {
        let refs: Vec<&str> = scopes.iter().map(String::as_str).collect();
        let served = Served {
            hello: settings_hello("m", RateLimit { calls: 100_000, per_ms: 1000 }),
            settings: None,
            vault: None,
            flows: None,
            assistant: with_domains.then(|| a2 as Arc<dyn iyakki_core_api::Assistant>),
            cameras: with_domains.then(|| c2 as Arc<dyn iyakki_core_api::Cameras>),
            stereo: None,
            rpc: None,
            appevents: None,
            ctx: CallContext::remote("amy", Transport::LocalSocket, &refs),
        };
        serve(l, Arc::new(served), s2).unwrap();
    });
    Machine { addr, stop, thread: Some(thread), assistant, cameras }
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn core(m: &Machine) -> SocketCore {
    SocketCore::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap())
}

const ALL: [&str; 4] = ["assistant:use", "assistant:approve", "cameras:view", "cameras:consent"];

fn spec() -> SessionSpec {
    SessionSpec {
        conversation: "main".into(),
        title: "Notes".into(),
        tools: vec![AppToolSpec { name: "add_note".into(), description: "adds a note".into(), schema: "{\"type\":\"object\"}".into(), approval: ToolApproval::Ask }],
        ..Default::default()
    }
}

#[test]
fn a_whole_assistant_turn_runs_over_the_socket_and_its_events_are_pushed() {
    let m = machine(&ALL, true);
    m.assistant.script(vec![FakeTurn::call("Adding.", "add_note", r#"{"text":"eggs"}"#), FakeTurn::say("Done.")]);
    let c = core(&m);
    let a = c.assistant();
    let sid = a.open("ignored", "sample", &spec()).unwrap().id;
    c.socket_assistant().subscribe(&sid).unwrap();
    a.send("ignored", &sid, "add eggs").unwrap();
    let mut seen: Vec<AssistEvent> = Vec::new();
    let mut approved = false;
    while !seen.last().is_some_and(AssistEvent::ends_turn) {
        for e in c.socket_assistant().wait_events(&sid).unwrap() {
            match &e {
                AssistEvent::Approval { call, .. } => {
                    a.decide("ignored", &sid, call, true).unwrap();
                    approved = true;
                }
                AssistEvent::ToolCall { call, .. } => a.answer("ignored", &sid, call, true, "added").unwrap(),
                _ => {}
            }
            seen.push(e);
        }
    }
    assert!(approved, "the card came through the push: {seen:?}");
    assert!(seen.iter().any(|e| matches!(e, AssistEvent::ToolCall { tool, .. } if tool == "add_note")), "{seen:?}");
    assert!(matches!(seen.last(), Some(AssistEvent::Final { text }) if text == "Done."), "{seen:?}");
    assert!(a.history("ignored", &sid).iter().any(|h| h.text == "Done."));
    assert!(a.poll("ignored", &sid).is_empty(), "nothing is left to ask for once the events are pushed");
    a.close("ignored", &sid);
    assert!(a.send("ignored", &sid, "x").is_err(), "a closed session is gone");
}

#[test]
fn a_yes_needs_its_own_scope_and_a_no_does_not() {
    let m = machine(&["assistant:use", "cameras:view"], true);
    m.assistant.script(vec![FakeTurn::call("Adding.", "add_note", "{}")]);
    let c = core(&m);
    let a = c.assistant();
    let sid = a.open("u", "sample", &spec()).unwrap().id;
    a.send("u", &sid, "add").unwrap();
    // the fake core queues its events at once; poll (not subscribed) hands them out
    let call = a.poll("u", &sid).into_iter().find_map(|e| if let AssistEvent::Approval { call, .. } = e { Some(call) } else { None }).expect("a card");
    let e = a.decide("u", &sid, &call, true).unwrap_err();
    assert!(e.contains("assistant:approve"), "{e}");
    a.decide("u", &sid, &call, false).unwrap();
}

#[test]
fn an_approval_mode_that_skips_cards_needs_the_yes_scope_and_the_kept_mode_is_read_back_over_the_socket() {
    use iyakki_core_api::assistant::{ContextItem, ContextKind, APPROVALS_ITEM};
    let item = |t: &str| ContextItem { kind: ContextKind::Other, name: APPROVALS_ITEM.into(), text: t.into() };
    // a connection that may use the assistant but not give the person's yes: Ask first is allowed, a skipping mode is not
    let m = machine(&["assistant:use"], true);
    let a = core(&m);
    let a = a.assistant();
    let sid = a.open("u", "sample", &spec()).unwrap().id;
    a.set_context("u", &sid, &[item("ask")]).unwrap();
    let e = a.set_context("u", &sid, &[item("kept")]).unwrap_err();
    assert!(e.contains("assistant:approve"), "{e}");
    let mut with_mode = spec();
    with_mode.conversation = "other".into();
    with_mode.context = vec![item("session")];
    assert!(a.open("u", "sample", &with_mode).unwrap_err().contains("assistant:approve"), "the spec of an open is gated the same way");
    assert!(!a.approvals_kept("u"));
    drop(m);
    // a connection that may: the core applies it, keeps it for the person and says so
    let m = machine(&ALL, true);
    let c = core(&m);
    let a = c.assistant();
    let sid = a.open("u", "sample", &spec()).unwrap().id;
    assert!(a.set_context("u", &sid, &[item("nonsense")]).unwrap_err().contains("ask, session or kept"));
    a.set_context("u", &sid, &[item("kept")]).unwrap();
    assert!(a.approvals_kept("u"));
    assert!(m.assistant.audit().iter().any(|l| l == "assistant.approvals sample kept"), "{:?}", m.assistant.audit());
    a.set_context("u", &sid, &[item("ask")]).unwrap();
    assert!(!a.approvals_kept("u"));
}

#[test]
fn a_connection_reaches_only_the_sessions_it_opened_and_a_domain_that_is_not_served_says_so() {
    let m = machine(&ALL, true);
    let (one, two) = (core(&m), core(&m));
    let sid = one.assistant().open("u", "sample", &spec()).unwrap().id;
    let e = two.assistant().send("u", &sid, "hello").unwrap_err();
    assert_eq!(e, "no such assistant session");
    assert!(two.assistant().poll("u", &sid).is_empty());
    // no scope at all: the domain is refused in words; a machine without the domains does not know them
    let none = machine(&[], true);
    assert!(core(&none).assistant().open("u", "sample", &spec()).unwrap_err().contains("assistant:use"));
    let bare = machine(&ALL, false);
    assert!(core(&bare).assistant().open("u", "sample", &spec()).unwrap_err().contains("does not serve assistant"));
    assert!(core(&bare).cameras().open("u", "sample", &ViewSpec { cameras: vec!["a".into()], ..Default::default() }).unwrap_err().contains("does not serve cameras"));
}

#[test]
fn a_camera_view_asks_the_person_and_a_big_picture_comes_in_chunks_that_fit_together() {
    let m = machine(&ALL, true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy").with_ptz());
    // 200 x 100 RGBA is 80 000 bytes: two chunks of at most 40 KiB
    let pic: Vec<u8> = (0..80_000u32).map(|i| (i % 251) as u8).collect();
    m.cameras.push_frame("front", 200, 100, pic.clone());
    let c = core(&m);
    let cams = c.cameras();
    assert_eq!(cams.list("u", "sample")[0].name, "Front door");
    let v = cams.open("u", "sample", &ViewSpec { cameras: vec!["front".into()], ..Default::default() }).unwrap();
    assert!(matches!(cams.state("u", &v.id).unwrap().phase, ViewPhase::AwaitingConsent { .. }));
    assert!(cams.frame("u", &v.id, "front", 0, FrameFormat::Rgba).unwrap().is_none(), "nothing before the card");
    assert_eq!(m.cameras.pulled("front"), 0);
    let call = cams.events("u", &v.id).into_iter().find_map(|e| if let iyakki_core_api::cameras::CamEvent::Approval { call, .. } = e { Some(call) } else { None }).expect("a card");
    cams.decide("u", &v.id, &call, true).unwrap();
    let f = cams.frame("u", &v.id, "front", 0, FrameFormat::Rgba).unwrap().expect("a picture");
    assert_eq!((f.width, f.height, f.data.len()), (200, 100, 80_000));
    assert_eq!(*f.data, pic, "the chunks fit together");
    assert!(cams.frame("u", &v.id, "front", f.seq, FrameFormat::Rgba).unwrap().is_none(), "nothing newer");
    let snap = cams.snapshot("u", &v.id, "front").unwrap();
    assert!(!snap.is_empty());
    cams.close("u", &v.id);
    assert!(cams.state("u", &v.id).is_err(), "closed");
}

#[test]
fn the_consent_scope_gates_a_yes_and_ending_the_connection_closes_what_it_opened() {
    let m = machine(&["cameras:view"], true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    let r = Remote::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap());
    let cams = iyakki_ui_client::facets::SocketCameras::new(r.connection());
    use iyakki_core_api::Cameras;
    let v = cams.open("u", "sample", &ViewSpec { cameras: vec!["front".into()], ..Default::default() }).unwrap();
    let call = cams.events("u", &v.id).into_iter().find_map(|e| if let iyakki_core_api::cameras::CamEvent::Approval { call, .. } = e { Some(call) } else { None }).unwrap();
    assert!(cams.decide("u", &v.id, &call, true).unwrap_err().contains("cameras:consent"));
    assert_eq!(m.cameras.open_views("amy"), 1);
    drop(cams);
    drop(r);
    // the connection is gone: the machine closes the view (the server thread notices the end of the stream; wait for it by asking the fake)
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while m.cameras.open_views("amy") != 0 && std::time::Instant::now() < end {
        std::thread::yield_now();
    }
    assert_eq!(m.cameras.open_views("amy"), 0, "a gone UI leaves no view open");
}

/// F-SDK-9980 (written first): "Allow and remember until I sign out" travels as its own call `cameras.decide_remember`, needs the consent scope like
/// any yes, is refused for a card that did not offer it, and the next open of the Cameras app's view comes back Open at once over the wire.
#[test]
fn a_remembered_yes_goes_over_the_socket_needs_the_consent_scope_and_the_next_view_opens_at_once() {
    use iyakki_core_api::cameras::CamEvent;
    use iyakki_core_api::Cameras;
    // without the consent scope: refused, and the card is still waiting
    let m = machine(&["cameras:view"], true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    let r = Remote::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap());
    let cams = iyakki_ui_client::facets::SocketCameras::new(r.connection());
    let spec = ViewSpec { cameras: vec!["front".into()], ..Default::default() };
    // a connection that may only look cannot name the machine's own Cameras app, whose view a remembered yes would open without a card
    assert!(cams.open("u", "cameras", &spec).unwrap_err().contains("cameras:consent"));
    let v = cams.open("u", "sample", &spec).unwrap();
    let call = cams.events("u", &v.id).into_iter().find_map(|e| if let CamEvent::Approval { call, .. } = e { Some(call) } else { None }).expect("a card");
    assert!(cams.decide_remember("u", &v.id, &call).unwrap_err().contains("cameras:consent"));
    assert!(matches!(cams.state("u", &v.id).unwrap().phase, ViewPhase::AwaitingConsent { .. }), "nothing was allowed");
    drop(cams);
    drop(r);
    // with it: a yes that is remembered, the next view is Open at once, another app's card offers its own choices
    let m = machine(&ALL, true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    let c = core(&m);
    let cams = c.cameras();
    let v = cams.open("u", "cameras", &spec).unwrap();
    let call = cams.events("u", &v.id).into_iter().find_map(|e| if let CamEvent::Approval { call, .. } = e { Some(call) } else { None }).unwrap();
    cams.decide_remember("u", &v.id, &call).unwrap();
    assert_eq!(cams.state("u", &v.id).unwrap().phase, ViewPhase::Open);
    cams.close("u", &v.id);
    let again = cams.open("u", "cameras", &spec).unwrap();
    assert_eq!(cams.state("u", &again.id).unwrap().phase, ViewPhase::Open, "no card the second time");
    assert!(cams.events("u", &again.id).iter().all(|e| !matches!(e, CamEvent::Approval { .. })));
    let other = cams.open("u", "sample", &spec).unwrap();
    let ev = cams.events("u", &other.id);
    let Some(CamEvent::Approval { call, remember, .. }) = ev.into_iter().find(|e| matches!(e, CamEvent::Approval { .. })) else { panic!("a card") };
    // D-CAM-CONSENT-CHOICES-1211: any app's whole-view card offers the choices now (the fake core keeps them); the yes of one app never opened another's view
    assert!(remember);
    cams.decide_remember("u", &other.id, &call).unwrap();
    assert_eq!(cams.state("u", &other.id).unwrap().phase, ViewPhase::Open);
}

/// D-CAM-CONSENT-ALL-1212 (written first): the four yes scopes travel over the socket (`cameras.decide_scope`, `offers_choices`, `camera_grants`,
/// `remove_camera_grant`, `app_closed`); a kept yes of ANY app skips its card, so a connection without the consent scope cannot name an app that holds one.
#[test]
fn the_four_scopes_go_over_the_socket_and_a_view_only_connection_cannot_name_an_app_that_holds_a_yes() {
    use iyakki_core_api::cameras::{CamEvent, GrantScope};
    use iyakki_core_api::Cameras;
    let spec = ViewSpec { cameras: vec!["front".into()], ..Default::default() };
    let card = |c: &dyn Cameras, v: &str| c.events("u", v).into_iter().find_map(|e| if let CamEvent::Approval { call, .. } = e { Some(call) } else { None }).expect("a card");
    // with the consent scope
    let m = machine(&ALL, true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    let c = core(&m);
    let cams = c.cameras();
    assert!(cams.offers_choices(), "the machine keeps the answers");
    for scope in [GrantScope::Once, GrantScope::WhileOpen, GrantScope::Session, GrantScope::Always] {
        let v = cams.open("u", "stereo", &spec).unwrap();
        let call = card(&*cams, &v.id);
        cams.decide_scope("u", &v.id, &call, scope).unwrap();
        assert_eq!(cams.state("u", &v.id).unwrap().phase, ViewPhase::Open, "{scope:?}");
        cams.close("u", &v.id);
        let kept = cams.camera_grants("u");
        assert_eq!(kept.iter().any(|g| g.app == "stereo" && g.scope == scope), scope != GrantScope::Once, "{scope:?}: {kept:?}");
        cams.app_closed("u", "stereo");
        cams.remove_camera_grant("u", "stereo").ok();
    }
    assert!(cams.camera_grants("u").is_empty());
    // a view-only connection: it may look, never answer, and never name an app that holds a yes
    let m = machine(&["cameras:view"], true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    let v = m.cameras.open("amy", "stereo", &spec).unwrap();
    let call = m.cameras.events("amy", &v.id).into_iter().find_map(|e| if let CamEvent::Approval { call, .. } = e { Some(call) } else { None }).unwrap();
    m.cameras.decide_scope("amy", &v.id, &call, GrantScope::Always).unwrap();
    let r = Remote::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap());
    let cams = iyakki_ui_client::facets::SocketCameras::new(r.connection());
    assert!(cams.camera_grants("u").iter().any(|g| g.app == "stereo"), "listing is free");
    assert!(cams.open("u", "stereo", &spec).unwrap_err().contains("cameras:consent"), "a kept yes is not a way round the card");
    let other = cams.open("u", "sample", &spec).unwrap();
    let call = cams.events("u", &other.id).into_iter().find_map(|e| if let CamEvent::Approval { call, .. } = e { Some(call) } else { None }).unwrap();
    assert!(cams.decide_scope("u", &other.id, &call, GrantScope::Always).unwrap_err().contains("cameras:consent"));
    assert!(cams.remove_camera_grant("u", "stereo").unwrap_err().contains("cameras:consent"));
    assert!(m.cameras.camera_grants("amy").iter().any(|g| g.app == "stereo"), "nothing was taken back");
}

/// Owner 2026-12-04 (written first): the saved choice of cameras travels as `cameras.saved_view` and `cameras.save_view`. Looking needs the view
/// scope; keeping a choice needs the consent scope (only the program that can ask the person is the Cameras app). Another person's camera is refused.
#[test]
fn a_saved_view_goes_over_the_socket_and_keeping_it_needs_the_consent_scope() {
    use iyakki_core_api::Cameras;
    let m = machine(&["cameras:view"], true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    m.cameras.add(FakeCam::new("eve", "Eve", "eve"));
    let r = Remote::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap());
    let cams = iyakki_ui_client::facets::SocketCameras::new(r.connection());
    assert!(cams.saved_view("u").is_empty());
    assert!(cams.save_view("u", &["front".into()]).unwrap_err().contains("cameras:consent"));
    assert!(m.cameras.saved_view("amy").is_empty(), "nothing was kept");
    drop(cams);
    drop(r);
    let m = machine(&ALL, true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    m.cameras.add(FakeCam::new("eve", "Eve", "eve"));
    let c = core(&m);
    let cams = c.cameras();
    cams.save_view("u", &["front".into()]).unwrap();
    assert_eq!(cams.saved_view("u"), vec!["front"]);
    assert_eq!(m.cameras.saved_view("amy"), vec!["front"], "kept in the core, for the signed-in person");
    assert!(cams.save_view("u", &["eve".into()]).is_err(), "another person's camera");
    cams.save_view("u", &[]).unwrap();
    assert!(cams.saved_view("u").is_empty());
}

/// D-CAM-WEBRTC-1216 (written first): the WebRTC choices travel as `cameras.webrtc_status` (free, view scope) and `cameras.webrtc_set` (consent scope).
#[test]
fn the_webrtc_choices_go_over_the_socket_and_changing_one_needs_the_consent_scope() {
    use iyakki_core_api::cameras::WebrtcSetting;
    use iyakki_core_api::Cameras;
    let m = machine(&["cameras:view"], true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    let r = Remote::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap());
    let cams = iyakki_ui_client::facets::SocketCameras::new(r.connection());
    assert_eq!(cams.webrtc_status("u").rows.len(), 1, "looking is free");
    assert!(cams.webrtc_set("u", "front", WebrtcSetting::BrowserCalls).unwrap_err().contains("cameras:consent"));
    assert!(m.cameras.webrtc_browser_camera("amy").is_none(), "nothing was kept");
    drop(cams);
    drop(r);
    let m = machine(&ALL, true);
    m.cameras.add(FakeCam::new("front", "Front door", "amy"));
    let c = core(&m);
    let cams = c.cameras();
    cams.webrtc_set("u", "front", WebrtcSetting::BrowserCalls).unwrap();
    assert_eq!(cams.webrtc_browser_camera("u").as_deref(), Some("front"));
    assert_eq!(m.cameras.webrtc_browser_camera("amy").as_deref(), Some("front"), "kept in the core, for the signed-in person");
    cams.webrtc_set("u", "", WebrtcSetting::BrowserNone).unwrap();
    assert!(m.cameras.webrtc_browser_camera("amy").is_none());
}

/// An app event feed with nothing in it that still holds the scope of the real one.
struct EmptyFeed;
impl AppEventFeed for EmptyFeed {
    fn register(&self, ctx: &CallContext, _event: &str, _filter: &str) -> CallResult<()> {
        iyakki_core_api::contract::guard(ctx, Scope::EVENTS_READ, Risk::Change)
    }
    fn events(&self, ctx: &CallContext, _resume: Resume, _limit: usize) -> CallResult<EventBatch<AppEventBody>> {
        iyakki_core_api::contract::guard(ctx, Scope::EVENTS_READ, Risk::Read)?;
        Ok(EventBatch { events: vec![], next: 0, gap: false })
    }
}

/// A machine that serves the sample flows (and no assistant), for the pushed flow events.
fn flows_machine(scopes: &[&str]) -> (String, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let scopes: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
    let thread = std::thread::spawn(move || {
        let refs: Vec<&str> = scopes.iter().map(String::as_str).collect();
        let served = Served {
            hello: settings_hello("m", RateLimit { calls: 100_000, per_ms: 1000 }),
            settings: None,
            vault: None,
            flows: Some(Arc::new(iyakki_core_fake::contract::FakeFlows::sample())),
            assistant: None,
            cameras: None,
            stereo: None,
            rpc: None,
            appevents: Some(Arc::new(EmptyFeed)),
            ctx: CallContext::remote("amy", Transport::LocalSocket, &refs),
        };
        serve(l, Arc::new(served), s2).unwrap();
    });
    (addr, stop, thread)
}

#[test]
fn flow_events_are_pushed_to_a_subscribed_connection_and_the_subscription_needs_the_read_scope() {
    // F-SPLIT-07: `flows.subscribe` pushes `{"push":"flows"}` lines as runs start, instead of the client asking `flows.events` again and again
    let (addr, stop, thread) = flows_machine(&["flows:read", "flows:run"]);
    let mut watcher = Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap();
    watcher.call("flows.subscribe", serde_json::json!({})).unwrap();
    watcher.call("flows.subscribe", serde_json::json!({})).unwrap(); // a second one is the same subscription
    let mut starter = Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap();
    starter.call("flows.start", serde_json::json!({"flow": "tidy", "idempotency_key": "push-key-1"})).unwrap();
    let mut kinds: Vec<String> = Vec::new();
    while !kinds.iter().any(|k| k == "started") {
        watcher.read_push().unwrap();
        for line in watcher.take_pushed() {
            if line["push"] == "flows" {
                kinds.extend(line["events"].as_array().unwrap().iter().filter_map(|e| e["body"]["type"].as_str().or_else(|| e["type"].as_str()).map(String::from)));
            }
        }
    }
    drop(watcher);
    drop(starter);
    stop.store(true, Ordering::Relaxed);
    let _ = thread.join();

    // without the read scope the subscription is refused, and so is the app event feed without its own scope
    let (addr, stop, thread) = flows_machine(&[]);
    let mut c = Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap();
    assert_eq!(c.call("flows.subscribe", serde_json::json!({})).unwrap_err().code, ErrorCode::Denied);
    assert_eq!(c.call("appevents.subscribe", serde_json::json!({})).unwrap_err().code, ErrorCode::Denied);
    drop(c);
    stop.store(true, Ordering::Relaxed);
    let _ = thread.join();
}

#[test]
fn app_events_are_subscribed_with_their_own_scope_and_the_domain_not_served_says_so() {
    let (addr, stop, thread) = flows_machine(&["events:read"]);
    let mut c = Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap();
    c.call("appevents.subscribe", serde_json::json!({})).unwrap();
    // flows are served but the scope of flows is not held
    assert_eq!(c.call("flows.subscribe", serde_json::json!({})).unwrap_err().code, ErrorCode::Denied);
    drop(c);
    stop.store(true, Ordering::Relaxed);
    let _ = thread.join();
    let m = machine(&ALL, true); // no flows, no app events served
    let mut c = Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap();
    assert_eq!(c.call("flows.subscribe", serde_json::json!({})).unwrap_err().code, ErrorCode::Unsupported);
    assert_eq!(c.call("appevents.subscribe", serde_json::json!({})).unwrap_err().code, ErrorCode::Unsupported);
}

/// A machine whose object calls say who is signed in on each connection (the way the core's `Host` does for the UI program).
struct SignedIn(&'static str);
impl iyakki_ui_client::server::RpcServe for SignedIn {
    fn call(&self, _ctx: &CallContext, _conn: u64, _obj: u64, _iface: &str, _method: &str, _args: serde_json::Value) -> CallResult<serde_json::Value> {
        Err(CallError::new(ErrorCode::Unsupported, "test.none", "no objects"))
    }
    fn release(&self, _conn: u64, _obj: Option<u64>) {}
    fn acting(&self, _conn: u64) -> Option<String> {
        Some(self.0.to_string())
    }
}

#[test]
fn on_the_screen_programs_door_the_assistant_runs_as_the_person_signed_in_on_that_connection() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let assistant = Arc::new(FakeAssistant::new());
    let (s2, a2) = (stop.clone(), assistant.clone());
    let thread = std::thread::spawn(move || {
        let served = Served {
            hello: settings_hello("m", RateLimit { calls: 100_000, per_ms: 1000 }),
            settings: None,
            vault: None,
            flows: None,
            assistant: Some(a2 as Arc<dyn iyakki_core_api::Assistant>),
            cameras: None,
            stereo: None,
            rpc: Some(Arc::new(SignedIn("bea"))),
            appevents: None,
            // the listener's own identity is a stand-in that is no account of the machine (the UI door's "ui")
            ctx: CallContext::remote("ui", Transport::LocalSocket, &["assistant:use"]),
        };
        serve(l, Arc::new(served), s2).unwrap();
    });
    let c = SocketCore::new(Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap());
    c.assistant().open("ignored", "chat", &spec()).expect("the session opens for the person of the connection");
    assert_eq!(assistant.session_users(), vec!["bea".to_string()], "the assistant ran as the signed-in person, not as the listener's stand-in");
    stop.store(true, Ordering::Relaxed);
    let _ = thread.join();
}

// F-IDE-42 (written before the call): the program asks the core whether Hands-off is offered; the answer is the core's, a connection that may not give the
// person's yes cannot set the word, and a computer that is not trusted refuses it in a sentence.
#[test]
fn hands_off_is_offered_only_as_the_core_says_and_needs_the_yes_scope_over_the_socket() {
    use iyakki_core_api::assistant::{ContextItem, ContextKind, APPROVALS_ITEM};
    let item = |t: &str| ContextItem { kind: ContextKind::Other, name: APPROVALS_ITEM.into(), text: t.into() };
    let m = machine(&["assistant:use"], true);
    let c = core(&m);
    let a = c.assistant();
    let sid = a.open("u", "sample", &spec()).unwrap().id;
    assert!(!a.hands_off_offered("u"));
    assert!(a.set_context("u", &sid, &[item("handsoff")]).unwrap_err().contains("assistant:approve"), "a skipping word needs the yes scope");
    drop(m);
    let m = machine(&ALL, true);
    let c = core(&m);
    let a = c.assistant();
    let sid = a.open("u", "sample", &spec()).unwrap().id;
    assert!(!a.hands_off_offered("u"), "the core says no until the computer is trusted");
    assert!(a.set_context("u", &sid, &[item("handsoff")]).unwrap_err().contains("trusted dev computer"));
    m.assistant.set_hands_off_trusted(true);
    assert!(a.hands_off_offered("u"), "the answer is read from the core, not remembered by the window");
    a.set_context("u", &sid, &[item("handsoff")]).unwrap();
    assert!(m.assistant.audit().iter().any(|l| l == "assistant.approvals sample handsoff"), "{:?}", m.assistant.audit());
    assert!(!a.approvals_kept("u"));
}

// F-SDK-7501 (written before the call): the window asks the core how long a waiting card has left, over the socket. The answer is the core's; a card
// that is not waiting, another call and a session the connection did not open all give nothing (no countdown is drawn).
#[test]
fn the_time_a_waiting_card_has_left_is_read_from_the_core_over_the_socket() {
    let m = machine(&ALL, true);
    let c = core(&m);
    let a = c.assistant();
    m.assistant.script(vec![FakeTurn::call("adding", "add_note", "{}")]);
    let sid = a.open("u", "sample", &spec()).unwrap().id;
    assert_eq!(a.approval_left("u", &sid, "call-1"), None, "no card waits yet");
    a.send("u", &sid, "go").unwrap();
    // a wall-clock wait (iyakki-testkit), not a count of attempts and a sleep
    let call = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
        a.poll("u", &sid).into_iter().find_map(|e| if let AssistEvent::Approval { call, .. } = e { Some(call) } else { None }).ok_or_else(|| "no approval card yet".to_string())
    });
    assert_eq!(a.approval_left("u", &sid, &call), None, "the core was told nothing about time and says nothing");
    m.assistant.set_approval_left(Some(540));
    assert_eq!(a.approval_left("u", &sid, &call), Some(540), "read from the core each time, not counted by the window");
    assert_eq!(a.approval_left("u", &sid, "other"), None);
    assert_eq!(a.approval_left("u", "as-nobody", &call), None, "a session the connection did not open is no session");
    a.decide("u", &sid, &call, true).unwrap();
    assert_eq!(a.approval_left("u", &sid, &call), None, "an answered card has no time left");
}

// KI-34202 (Lenovo 2026-12-17, written before the call; red: `SocketAssistant` had no `picture`, so the trait's default `NotOffered` answered and the Chat in the UI
// program never asked the core for a picture: no picture under `show_svg`, no audit line): the window asks the core for a picture over the socket, in chunks
// (a line is 64 KiB), and gets the core's own answer: the pixels, the sentence of a refusal, "ask again" or nothing offered; only for a session the connection opened.
#[test]
fn the_picture_of_an_address_or_a_path_is_asked_of_the_core_over_the_socket_in_chunks() {
    use iyakki_core_api::assistant::AnswerPicture as A;
    let m = machine(&ALL, true);
    let c = core(&m);
    let a = c.assistant();
    let sid = a.open("u", "sample", &spec()).unwrap().id;
    // 200 x 150 pixels: 120 000 bytes, three chunks of 40 KiB
    let rgba: Vec<u8> = (0..200u32 * 150 * 4).map(|i| (i % 251) as u8).collect();
    m.assistant.set_picture("/var/lib/iyakki/work/u/chat-1/drawing.svg", A::Ready { width: 200, height: 150, rgba: rgba.clone() });
    m.assistant.set_picture("https://example.org/x.png", A::Failed("the person said no".into()));
    m.assistant.set_picture("/p/wait.png", A::Pending);
    assert!(a.picture("u", &sid, "/var/lib/iyakki/work/u/chat-1/drawing.svg") == A::Ready { width: 200, height: 150, rgba }, "the pixels arrive whole and in order");
    assert_eq!(a.picture("u", &sid, "https://example.org/x.png"), A::Failed("the person said no".into()));
    assert_eq!(a.picture("u", &sid, "/p/wait.png"), A::Pending);
    assert_eq!(a.picture("u", &sid, "/p/unknown.png"), A::NotOffered);
    assert_eq!(a.picture("u", "as-nobody", "/p/wait.png"), A::NotOffered, "a session the connection did not open is no session");
}

// F-SDK-8900 (written before the fields): the typed fields of a model choice cross the socket, and an untyped choice crosses as it always did.
#[test]
fn the_typed_fields_of_a_model_choice_cross_the_socket() {
    let m = machine(&ALL, true);
    m.assistant.add_model(iyakki_core_api::assistant::Choice::model("copilot/gpt", "Copilot", "GPT 6", 200_000, "1x", true));
    let c = core(&m);
    let list = c.assistant().models("u");
    assert_eq!(list.len(), 3);
    assert_eq!((list[0].provider.as_str(), list[0].context, list[0].sign_in), ("", 0, false), "an untyped choice says nothing typed");
    assert_eq!((list[2].provider.as_str(), list[2].name.as_str(), list[2].context, list[2].cost.as_str(), list[2].sign_in), ("Copilot", "GPT 6", 200_000, "1x", true));
    assert!(list[2].label.contains("Sign in first"), "{}", list[2].label);
}
