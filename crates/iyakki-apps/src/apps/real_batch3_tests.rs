//! SDK Test batch 3 (lane sdk70c, 2026-12-13): the chat tools of SDK apps and the Chat's own tools, run over the REAL stores of the core (the run store, the inbox store with its
//! audit log, the firewall engine, the person's app data in `AgentCore` over `Services`, the doctor's findings) and not over an in-memory port or `FakeCore`.
//! Not covered: a model choosing the tools, a card drawn on a screen, a run that is still going (no model), real drives or a real kernel firewall table.
//! To remove: delete this file and its `mod` line.

use std::sync::{Arc, Mutex};

use iyakki_agent::agent::{Risk, ToolDef};
use iyakki_chatrun::apps::chat_settings::Env;
use iyakki_shared::agent::Tools;
use iyakki_shared::settingstools::SettingsTools;
use serde_json::json;

use super::conformance_real::cx;
use super::AppCx;
use iyakki_shared::inbox::TaskSort;
const TS: TaskSort = TaskSort::Due;

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

/// A context whose core is the real `AgentCore` over the test services.
fn real_cx(tag: &str) -> AppCx {
    let mut cx = cx(tag);
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)));
    cx
}

fn audit_lines(cx: &AppCx) -> String {
    cx.audit.recent(400).join("\n")
}

fn seed_run(cx: &AppCx, user: &str, id: &str, prompt: &str, started: u64) {
    use iyakki_shared::agent::RunEvent;
    use iyakki_shared::runs::RunLog;
    let log = RunLog { id: id.into(), session: None, task_id: None, row: None, agent: None, origin: None, user: user.into(), started, prompt: prompt.into(), status: "completed".into(), events: vec![RunEvent::Final { text: "done".into() }] };
    cx.runs().save(&log).unwrap();
}

// ---- F-SDK-1004: the INBOX app's tools over the real inbox store

#[test]
fn the_inbox_tools_add_move_prioritise_and_delete_tasks_in_the_real_inbox_store_and_write_the_audit() {
    let cx = real_cx("b3-inbox-tools");
    let user = cx.session.user.clone();
    let mut app = iyakki_app_inbox::InboxApp::new(Box::new(super::inbox_sdk::CoreInboxPort::new(&cx)));
    assert_eq!(app.run_tool("inbox_tasks_list", "{}").unwrap(), "No tasks.");
    assert_eq!(app.run_tool("inbox_task_add", r#"{"title":"Pay rent","due":"2030-01-01","priority":"high"}"#).unwrap(), "Task added: Pay rent.");
    assert!(app.run_tool("inbox_task_add", r#"{"title":"x","priority":"urgent"}"#).is_err());
    assert!(app.run_tool("inbox_task_add", r#"{"title":"  "}"#).is_err());
    let list = app.run_tool("inbox_tasks_list", "{}").unwrap();
    assert!(list.contains("pending, high, due 2030-01-01") && list.contains("Pay rent"), "{list}");
    let id = list.split(':').next().unwrap().trim().to_string();
    assert!(app.run_tool("inbox_task_move", &format!(r#"{{"id":"{id}","state":"doing"}}"#)).unwrap().contains("is now doing"));
    assert!(app.run_tool("inbox_task_move", &format!(r#"{{"id":"{id}","state":"flying"}}"#)).is_err());
    assert!(app.run_tool("inbox_task_priority", &format!(r#"{{"id":"{id}"}}"#)).unwrap().starts_with("Priority of"));
    // the real store holds what the tools did, for this person only
    let store = cx.inbox();
    let tasks = store.tasks(&user, TS);
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    assert_eq!(tasks[0].title, "Pay rent");
    assert!(store.tasks("somebody-else", TS).is_empty());
    assert_eq!(app.run_tool("inbox_task_delete", &format!(r#"{{"id":"{id}"}}"#)).unwrap(), "Task deleted.");
    assert!(store.tasks(&user, TS).is_empty());
    assert!(app.run_tool("inbox_task_delete", &format!(r#"{{"id":"{id}"}}"#)).is_err(), "once");
    assert!(app.run_tool("nothing", "{}").is_err());
    let a = audit_lines(&cx);
    assert!(a.contains("inbox"), "the real audit log keeps the inbox changes: {a}");
}

#[test]
fn the_inbox_note_tools_list_the_real_stores_notes_and_mute_one_through_its_rules() {
    let cx = real_cx("b3-inbox-notes");
    let user = cx.session.user.clone();
    let id = cx.inbox().add(&user, iyakki_shared::inbox::Kind::Info, "Dentist on Friday", "bring the card", "mail", None, iyakki_clock::now_unix() - 5).unwrap().id;
    let mut app = iyakki_app_inbox::InboxApp::new(Box::new(super::inbox_sdk::CoreInboxPort::new(&cx)));
    let list = app.run_tool("inbox_notes_list", "{}").unwrap();
    assert!(list.contains("Dentist on Friday"), "{list}");
    assert!(app.run_tool("inbox_note_mute", &format!(r#"{{"id":"{id}"}}"#)).is_ok());
    assert!(app.run_tool("inbox_note_mute", r#"{"id":"no-such-note"}"#).is_err());
    assert!(app.run_tool("inbox_group_lines", r#"{"id":"zz"}"#).is_err());
}

// ---- F-SDK-282 and F-SDK-324: the tools of the RUNS screen and of the Chat over the real run store

#[test]
fn the_runs_app_tools_list_and_read_real_recorded_runs_and_refuse_what_is_not_going_on() {
    let cx = real_cx("b3-runs-app");
    let user = cx.session.user.clone();
    seed_run(&cx, &user, "aaaaaaaa0001", "Tidy the notes folder", 1_000_000);
    seed_run(&cx, &user, "aaaaaaaa0002", "Summarise the week", 2_000_000);
    seed_run(&cx, "somebody-else", "aaaaaaaa0003", "Not yours", 3_000_000);
    let mut app = iyakki_app_runs::RunsApp::new(Box::new(super::runs_sdk::CoreRunsPort::new(&cx)));
    let said = app.run_tool("runs_list", "{}").unwrap();
    assert!(said.starts_with("2 runs:") && said.contains("aaaaaaaa0001") && said.contains("aaaaaaaa0002") && !said.contains("aaaaaaaa0003"), "{said}");
    assert!(said.find("aaaaaaaa0002").unwrap() < said.find("aaaaaaaa0001").unwrap(), "newest first: {said}");
    let got = app.run_tool("runs_get", r#"{"id":"aaaaaaaa0002"}"#).unwrap();
    assert!(got.starts_with("Run aaaaaaaa0002 is completed.") && got.contains("answer: done") && got.contains("Nothing waits"), "{got}");
    assert_eq!(app.run_tool("runs_get", r#"{"id":"aaaaaaaa0003"}"#).unwrap_err(), "no such run", "another person's run is never an answer");
    assert_eq!(app.run_tool("runs_get", r#"{"id":"../x"}"#).unwrap_err(), "that is not a run id");
    assert!(app.run_tool("runs_stop", r#"{"id":"aaaaaaaa0002"}"#).unwrap_err().contains("not going on"), "a finished run is not asked to stop");
    assert_eq!(app.run_tool("runs_approve", r#"{"run":"aaaaaaaa0002"}"#).unwrap_err(), "Nothing waits for an answer in that run.");
    assert!(app.run_tool("runs_delete", "{}").unwrap_err().contains("no tool"));
}

#[test]
fn the_chat_runs_tools_list_read_and_delete_real_runs_of_the_person_only_and_audit_the_delete() {
    let cx = real_cx("b3-runs-chat");
    let user = cx.session.user.clone();
    seed_run(&cx, &user, "bbbbbbbb0001", "Sort the photos", 1_000_000);
    seed_run(&cx, "somebody-else", "bbbbbbbb0002", "Not yours", 2_000_000);
    let audits: Arc<Mutex<Vec<String>>> = Arc::default();
    let a2 = audits.clone();
    let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
    let t = SettingsTools::new(Arc::new(NoTools), true, iyakki_chatrun::apps::chat_runs::entries(&super::chat_port::CxChat(&cx), &env));
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
    assert_eq!((risk("runs_list"), risk("runs_get"), risk("runs_stop"), risk("run_delete")), (Risk::Safe, Risk::Safe, Risk::Ask, Risk::Ask));
    let l = t.call("runs_list", &json!({})).unwrap();
    assert!(l.contains("bbbbbbbb0001") && l.contains("Sort the photos") && !l.contains("bbbbbbbb0002"), "{l}");
    let g = t.call("runs_get", &json!({"id": "bbbbbbbb0001"})).unwrap();
    assert!(g.contains("Sort the photos") || g.contains("done"), "{g}");
    assert!(t.call("runs_get", &json!({"id": "bbbbbbbb0002"})).is_err(), "another person's run is no such run");
    assert!(t.call("runs_get", &json!({"id": "../x"})).is_err());
    assert!(t.call("runs_stop", &json!({"id": "bbbbbbbb0001"})).is_err(), "a finished run does not go on");
    assert!(t.call("run_delete", &json!({"id": "bbbbbbbb0002"})).is_err(), "never another person's");
    assert!(cx.runs().load("somebody-else", "bbbbbbbb0002").is_ok(), "it was not deleted");
    t.call("run_delete", &json!({"id": "bbbbbbbb0001"})).unwrap();
    assert!(cx.runs().load(&user, "bbbbbbbb0001").is_err(), "gone from the real store");
    assert!(t.call("runs_list", &json!({})).unwrap().contains("No agent runs"));
    assert!(audits.lock().unwrap().iter().any(|l| l.contains("runs.delete")), "{:?}", audits.lock().unwrap());
}

// ---- F-SDK-261: the Firewall status tool over the real firewall engine

#[test]
fn the_firewall_status_tool_reads_the_real_engine_the_way_the_screen_does_and_follows_a_change() {
    use iyakki_fw::model::{Kind, Rule};
    let cx = cx("b3-firewall-tool");
    let asked: super::sdk_apps::Asked = Default::default();
    let h = super::firewall_sdk::tests::handle();
    let port = super::firewall_sdk::CoreFirewallPort::new(h.clone(), iyakki_fw::blocked::BlockLog::new(), cx.audit.clone(), &cx.session.user, asked);
    let mut app = iyakki_app_firewall::FirewallApp::new(Box::new(port));
    let before = app.run_tool("firewall_status", "{}").unwrap();
    assert!(before.starts_with("The firewall is"), "{before}");
    {
        let mut e = h.lock();
        let mut c = e.config().clone();
        c.add(Rule::new(Kind::Ip, "192.168.50.10"));
        e.propose(c, "settings").unwrap();
    }
    let one = app.run_tool("firewall_status", "{}").unwrap();
    assert!(one.contains("1 rule allowed"), "the real engine's rule is in the answer: {one}");
    {
        let mut e = h.lock();
        let mut c = e.config().clone();
        c.add(Rule::new(Kind::Ip, "192.168.50.11"));
        e.propose(c, "settings").unwrap();
    }
    let _ = h.lock().keep("settings");
    let kept = app.run_tool("firewall_status", "{}").unwrap();
    assert!(kept.starts_with("The firewall is") && kept.contains("2 rules allowed"), "the tool reads the real engine again: {kept}");
    assert!(app.run_tool("firewall_set", "{}").unwrap_err().contains("no tool"));
    assert!(audit_lines(&cx).contains("firewall.tile.read"), "{}", audit_lines(&cx));
}

// ---- F-SDK-685: the Chat's `widgets_reports` over the person's real app data

#[test]
fn the_widgets_reports_tool_reads_the_real_app_data_of_the_person_and_never_another_persons() {
    use iyakki_app_widgets::port::REPORTS_DIR;
    use iyakki_app_widgets::report::Report;
    let cx = real_cx("b3-widgets-reports");
    let user = cx.session.user.clone();
    let put = |u: &str, r: &Report| {
        cx.core.app_data().set(u, iyakki_app_widgets::ID, &format!("{REPORTS_DIR}{}.json", r.id), &r.to_json()).unwrap();
        cx.core.app_data().set(u, iyakki_app_widgets::ID, &format!("{REPORTS_DIR}{}.md", r.id), &r.to_markdown()).unwrap();
    };
    let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
    let t = SettingsTools::new(Arc::new(NoTools), true, iyakki_chatrun::apps::chat_widgets::entries(&super::chat_port::CxChat(&cx), &env));
    assert_eq!(t.defs().iter().find(|d| d.spec.name == "widgets_reports").unwrap().risk, Risk::Safe);
    assert_eq!(t.call("widgets_reports", &json!({})).unwrap(), "No reports saved on the bench yet.");
    let a = Report { id: "2026-11-27-1".into(), date: "2026-11-27".into(), component: "ListView".into(), severity: "Major".into(), did: "tapped".into(), happened: "nothing".into(), ..Report::default() };
    let b = Report { id: "2026-11-27-2".into(), date: "2026-11-27".into(), component: "Table".into(), severity: "Minor".into(), ..Report::default() };
    put(&user, &a);
    put(&user, &b);
    put("somebody-else", &Report { id: "2026-11-27-9".into(), component: "Theirs".into(), ..Report::default() });
    let list = t.call("widgets_reports", &json!({})).unwrap();
    assert!(list.starts_with("2 reports:") && list.find("2026-11-27-2").unwrap() < list.find("2026-11-27-1").unwrap() && !list.contains("Theirs"), "{list}");
    let md = t.call("widgets_reports", &json!({"id": "2026-11-27-1"})).unwrap();
    assert!(md.contains("# ListView (Major)") && md.contains("tapped"), "{md}");
    let js = t.call("widgets_reports", &json!({"id": "2026-11-27-1", "format": "json"})).unwrap();
    assert_eq!(Report::from_json(&js).unwrap().component, "ListView");
    assert_eq!(t.call("widgets_reports", &json!({"id": "2026-11-27-9"})).unwrap_err(), "no such report");
    for bad in ["../x", "a/b", "2026-11-27-1.json"] {
        assert!(t.call("widgets_reports", &json!({"id": bad})).unwrap_err().contains("give the report"), "{bad}");
    }
    assert_eq!(cx.core.app_data().keys(&user, iyakki_app_widgets::ID).len(), 4, "nothing was written or removed by the tool");
}

// ---- F-SDK-904: the DOCTOR tools over the real findings

#[test]
fn the_doctor_read_tools_list_the_real_findings_and_the_bundle_text_without_a_secret() {
    let cx = cx("b3-doctor-tools");
    let mut app = iyakki_app_doctor::DoctorApp::new(Box::new(super::doctor_sdk::CoreDoctorPort::new(&cx)));
    let specs = iyakki_app_doctor::tool_specs();
    let ask = |n: &str| specs.iter().find(|t| t.name == n).unwrap_or_else(|| panic!("{n}")).ask;
    assert!(ask("doctor_share_save") && ask("doctor_fix") && ask("doctor_devmode_extend"));
    assert!(!ask("doctor_findings") && !ask("doctor_check") && !ask("doctor_share_preview"));
    let said = app.run_tool("doctor_findings", "{}").unwrap();
    assert!(!said.is_empty(), "the real findings of this machine answer in words");
    let again = app.run_tool("doctor_check", "{}").unwrap();
    assert!(!again.is_empty());
    let preview = app.run_tool("doctor_share_preview", "{}").unwrap();
    assert!(!preview.contains("rootpass12"), "the bundle never carries the password: {preview}");
    assert!(app.run_tool("doctor_fix", r#"{"id":"no-such-finding"}"#).is_err());
    assert!(app.run_tool("nothing", "{}").is_err());
}

// ---- F-SDK-191, 191b, 213, 213b, 214, 214b: the SDK's event router over the REAL core's event engine through `CoreEventsPort`

mod real_events {
    use std::cell::RefCell;
    use std::rc::Rc;

    use iyakki_core_api::appevents::{payload, Val};
    use iyakki_ui_sdk::events::{EventActions, EventRouter, EventsError, EventsPort};

    use super::super::events_port::CoreEventsPort;
    use super::real_cx;

    #[derive(Default)]
    struct Acts {
        notes: Vec<String>,
    }
    impl EventActions for Acts {
        fn notify(&mut self, text: &str) -> Result<(), String> {
            self.notes.push(text.into());
            Ok(())
        }
        fn start_flow(&mut self, _name: &str) -> Result<(), String> {
            Err("no flow here".into())
        }
        fn call_tool(&mut self, _tool: &str, _args: &str) -> Result<String, String> {
            Err("no tool here".into())
        }
    }

    #[test]
    fn a_handler_hears_what_the_real_engine_emits_after_registering_and_only_while_the_scope_is_held() {
        let cx = real_cx("b3-events-handler");
        let user = cx.session.user.clone();
        let mut port = CoreEventsPort::new(cx.core.clone(), &user, "sample");
        let heard: Rc<RefCell<Vec<(String, bool)>>> = Rc::default();
        let h = heard.clone();
        let mut router = EventRouter::new().on("power.source", move |e, a| {
            h.borrow_mut().push((e.text("source").unwrap_or("?").to_string(), e.late));
            let _ = a.notify("power changed");
        });
        // an app nobody approved cannot hear the event, and the refusal is the core's sentence
        let mut ghost = CoreEventsPort::new(cx.core.clone(), &user, "ghost-app");
        match ghost.register("power.source", "") {
            Err(EventsError::Refused(s)) => assert!(s.contains("events.power"), "{s}"),
            other => panic!("{other:?}"),
        }
        assert!(router.register_all(&mut port).is_empty(), "a built-in app holds the scope in the core's own table");
        assert_eq!(port.registrations().len(), 1);
        let mut acts = Acts::default();
        router.begin(&mut port, &mut acts);
        assert_eq!(cx.core.app_events().emit("power.source", Some(&user), payload(&[("source", Val::Text("battery".into()))])).unwrap(), 1, "one listener");
        assert_eq!(router.pump(&mut port, &mut acts), 1);
        assert_eq!(heard.borrow().as_slice(), [("battery".to_string(), false)]);
        assert_eq!(acts.notes, ["power changed"]);
        // an event never reaches the handler twice, and another person's event is not heard
        assert_eq!(router.pump(&mut port, &mut acts), 0);
        let before = router.last_seq();
        cx.core.app_events().emit("power.source", Some("somebody-else"), payload(&[("source", Val::Text("ac".into()))])).unwrap();
        assert_eq!(router.pump(&mut port, &mut acts), 0);
        assert_eq!(router.last_seq(), before);
        // what happens while the app is closed waits and is marked late at the next start
        port.stop();
        cx.core.app_events().emit("power.source", Some(&user), payload(&[("source", Val::Text("ac".into()))])).unwrap();
        let mut again = EventRouter::new().on("power.source", {
            let h = heard.clone();
            move |e, _| h.borrow_mut().push((e.text("source").unwrap_or("?").to_string(), e.late))
        });
        again.begin(&mut port, &mut acts);
        assert_eq!(heard.borrow().last().unwrap(), &("ac".to_string(), true), "{:?}", heard.borrow());
        // a switch turned off by the person stops the registration from hearing
        port.unregister("power.source", "").unwrap();
        assert!(port.registrations().is_empty());
    }

    #[test]
    fn a_permission_change_is_told_to_the_app_it_is_about_and_to_no_other_app_or_person_without_a_registration() {
        let cx = real_cx("b3-events-perm");
        let user = cx.session.user.clone();
        let seen: Rc<RefCell<Vec<(Vec<String>, String, bool, bool)>>> = Rc::default();
        let s = seen.clone();
        let mut router = EventRouter::new().on_permissions(move |c, e, _| s.borrow_mut().push((c.granted.clone(), c.by.clone(), c.restart, e.late)));
        let mut sample = CoreEventsPort::new(cx.core.clone(), &user, "sample");
        assert!(router.register_all(&mut sample).is_empty(), "the permission event needs no registration");
        let mut acts = Acts::default();
        router.begin(&mut sample, &mut acts);
        cx.core.app_events().permissions_changed(&user, "sample", &["events.network".to_string()], &[], "administrator", true).unwrap();
        assert_eq!(router.pump(&mut sample, &mut acts), 1);
        assert_eq!(seen.borrow()[0], (vec!["events.network".to_string()], "administrator".to_string(), true, true), "the real engine marks it late: the person acted before the app polled");
        // another app of the same person and the same app of another person hear nothing
        let mut other_app = CoreEventsPort::new(cx.core.clone(), &user, "ghost-app");
        other_app.start();
        let mut other_person = CoreEventsPort::new(cx.core.clone(), "somebody-else", "sample");
        other_person.start();
        assert!(other_app.poll(10).is_empty() && other_person.poll(10).is_empty(), "told to the app it is about only");
        // the app reads what it holds now from the core
        assert!(sample.capabilities().iter().any(|c| c.starts_with("events.")), "{:?}", sample.capabilities());
        // a change while the app was closed is late
        sample.stop();
        cx.core.app_events().permissions_changed(&user, "sample", &["events.power".to_string()], &[], "person", false).unwrap();
        let mut again = EventRouter::new().on_permissions({
            let s = seen.clone();
            move |c, e, _| s.borrow_mut().push((c.granted.clone(), c.by.clone(), c.restart, e.late))
        });
        again.begin(&mut sample, &mut acts);
        let last = seen.borrow().last().cloned().unwrap();
        assert_eq!((last.0, last.1, last.3), (vec!["events.power".to_string()], "person".to_string(), true), "{:?}", seen.borrow());
    }
}

// ---- F-SDK-194: the SAMPLE Events pane over the REAL event engine and the real action book

#[test]
fn the_sample_events_pane_hears_power_from_the_real_engine_and_a_late_one_is_marked_late() {
    use iyakki_core_api::appevents::{payload, Val};
    use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
    use iyakki_ui_sdk::event::Phase;
    use iyakki_ui_sdk::host::Host;
    use iyakki_ui_sdk::list::Op;
    let cx = real_cx("b3-sample-events");
    let user = cx.session.user.clone();
    let id = iyakki_app_sample::ID;
    // the app was away: the real engine holds a power change for it (the app registered earlier)
    cx.core.app_events().register(&user, id, "power.source", "").unwrap();
    cx.core.app_events().emit("power.source", Some(&user), payload(&[("source", Val::Text("battery".into()))])).unwrap();
    let app = iyakki_app_sample::SampleApp::new().with_events(Box::new(super::events_port::CoreEventsPort::new(cx.core.clone(), &user, id)), Box::new(super::events_port::CoreEventActions::new(cx.core.clone(), &user, id)));
    let mut h = Host::new(app, iyakki_ui_sdk::look::Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[id])), Box::new(MemWallpaper::default()));
    let texts = |h: &mut Host<iyakki_app_sample::SampleApp>| -> String { h.record().ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect::<Vec<_>>().join("\n") };
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with("Events").then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).expect("the Events tab");
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
    let t = texts(&mut h);
    assert!(t.contains("Power: battery") && t.contains("power battery (late)"), "what waited in the real engine is handled first and marked late: {t}");
    // a live one arrives on the tick
    cx.core.app_events().emit("power.source", Some(&user), payload(&[("source", Val::Text("ac".into()))])).unwrap();
    h.tick(10);
    let t = texts(&mut h);
    assert!(t.contains("Power: ac"), "{t}");
    // the scope the app does not hold is refused by the core in a sentence (the pane shows it)
    assert!(t.contains("not heard yet"), "the other events were not emitted: {t}");
}
