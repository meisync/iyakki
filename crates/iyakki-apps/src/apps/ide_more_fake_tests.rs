//! The IDE functions that take `&dyn IdePortMore` instead of the shell context (alpha.11 IDE split): a workspace opens, files open, tasks start and the
//! docked preview takes events through a fake port, with no shell between. The facets a test needs from a real stack (the agent's functions, the task
//! manager) are handed to the fake from a test context; everything the IDE says about the person and what is recorded comes from the fake.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_core_api::Core;
use iyakki_sec::policy::{CliLevel, Role};

use super::board::BoardAct;
use super::edit::EditApp;
use super::ide::{IdeApp, MainTab, Owner};
use super::ide_bottom::Tab as BTab;
use super::ide_port::{CxIde, FakeIdePort, IdePort};
use super::ide_port_more::{FakeIdeMore, IdePortMore};
use super::ide_preview::CLOSE;
use super::AppCx;
use crate::apps::tests::{cx_with_admin_store, temp_dir};
use crate::ui::{Event, Key};

/// The tools a task run would get: none (the tests start no run).
struct NoTools;
impl iyakki_shared::agent::Tools for NoTools {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![]
    }
    fn call(&self, _name: &str, _args: &serde_json::Value) -> Result<String, String> {
        Err("none".into())
    }
    fn describe(&self, _name: &str, _args: &serde_json::Value) -> String {
        String::new()
    }
}

/// A test context (only its real facets are used), the folder the person may use, and the fake port over the same data folder.
fn world(tag: &str) -> (AppCx, PathBuf, FakeIdeMore) {
    let cx = cx_with_admin_store(tag);
    let base = std::fs::canonicalize(temp_dir(&format!("idemore-{tag}"))).unwrap();
    let real = CxIde(&cx);
    let fake = FakeIdePort::new("root", Role::Admin, cx.data_dir(), real.core(), real.settings())
        .with_tasks_facet(real.tasks_facet())
        .with_inbox(real.inbox())
        .with_runs(real.runs())
        .with_chat_backend(Arc::new(iyakki_shared::chat::Unconfigured));
    let mut p = FakeIdeMore::new(fake).with_agent(cx.agent.clone());
    p.base.policy.fs_read = vec![base.display().to_string()];
    p.base.policy.fs_write = vec![base.display().to_string()];
    p.base.policy.cli = CliLevel::Full;
    p.base.policy.agent = true;
    p.base.tools = Some(Arc::new(NoTools));
    (cx, base, p)
}

fn project(base: &Path, name: &str) -> PathBuf {
    let d = base.join(name);
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(d.join("notes.txt"), "hello\nsecond line\n").unwrap();
    d
}

fn opened(tag: &str) -> (AppCx, PathBuf, FakeIdeMore, IdeApp) {
    let (cx, base, p) = world(tag);
    let mut app = IdeApp::new(&cx);
    let d = project(&base, "alpha");
    app.add_and_open("Alpha", &d, &p).unwrap();
    (cx, d, p, app)
}

#[test]
fn a_workspace_opens_through_the_fake_port_and_every_step_is_audited_as_the_signed_in_person() {
    let (_cx, d, p, mut app) = opened("open");
    assert_eq!(app.active_ws().unwrap().meta.name, "Alpha");
    let lines = p.base.audited();
    assert!(lines.iter().any(|l| l.0 == "root" && l.1 == "ide.workspace.add"), "{lines:?}");
    assert!(lines.iter().any(|l| l.0 == "root" && l.1 == "ide.workspace.open"), "{lines:?}");
    let attached = p.base.fleet_attached();
    assert_eq!(attached.len(), 1, "full command-line permission and not read-only: the workspace joins the fleet");
    assert_eq!(attached[0].0, std::fs::canonicalize(&d).unwrap());
    app.close_ws(0, &p);
    assert!(app.active_ws().is_none());
}

#[test]
fn a_folder_outside_the_readable_scope_is_refused_before_anything_is_written_or_audited() {
    let (cx, base, mut p) = world("scope");
    let mut app = IdeApp::new(&cx);
    let d = project(&base, "alpha");
    p.base.policy.fs_read = vec![base.join("only-here").display().to_string()];
    let e = app.add_and_open("Alpha", &d, &p).unwrap_err();
    assert!(e.contains("outside the folders your account may read"), "{e}");
    assert!(p.base.audited().is_empty(), "nothing was done, so nothing is logged");
    assert!(app.active_ws().is_none());
}

#[test]
fn creating_a_workspace_names_the_parent_and_the_write_scope_when_it_refuses() {
    let (cx, base, mut p) = world("create");
    let mut app = IdeApp::new(&cx);
    let e = app.create_workspace("Beta", Path::new(""), false, &p).unwrap_err();
    assert!(e.starts_with("Choose a parent folder"), "{e}");
    p.base.policy.fs_write = vec![base.join("only-here").display().to_string()];
    let e = app.create_workspace("Beta", &base, false, &p).unwrap_err();
    assert!(e.contains("outside the folders your account may write"), "{e}");
    assert!(p.base.audited().is_empty());
}

#[test]
fn the_default_parent_is_the_remembered_folder_when_the_person_may_write_there_else_their_own_folder() {
    let (cx, base, mut p) = world("parent");
    let mut app = IdeApp::new(&cx);
    let remembered = base.join("remembered");
    std::fs::create_dir_all(&remembered).unwrap();
    app.reg.parent = Some(remembered.display().to_string());
    assert_eq!(app.default_parent(&p), remembered);
    p.base.policy.fs_write = vec![base.join("only-here").display().to_string()];
    assert_eq!(app.default_parent(&p), app.fallback_parent(), "no writable remembered folder and no home: the account's own folder");
}

#[test]
fn the_new_workspace_form_offers_the_default_parent_the_port_decides() {
    let (cx, _base, mut p) = world("form");
    let mut app = IdeApp::new(&cx);
    p.base.policy.fs_write = vec!["/nowhere".into()];
    app.open_new_workspace_form(&p);
    assert!(app.modal.is_some(), "the form is open");
    assert_eq!(app.default_parent(&p), app.fallback_parent());
}

#[test]
fn deploy_names_the_reason_it_is_off_from_the_ports_policy() {
    let (_cx, _d, mut p, app) = opened("deploy");
    let w = app.active_ws().unwrap();
    assert!(w.deploy_block(&p).unwrap().contains("no cluster is connected"), "full permission, no cluster");
    p.base.policy.cli = CliLevel::Restricted;
    assert!(w.deploy_block(&p).unwrap().contains("may not run programs"));
}

#[test]
fn tasks_need_the_full_command_line_permission_the_port_reports() {
    let (_cx, _d, mut p, mut app) = opened("tasks");
    p.base.policy.cli = CliLevel::Restricted;
    let e = app.spawn_tasks(vec![], &p).unwrap_err();
    assert!(e.contains("full command-line permission"), "{e}");
    p.base.policy.cli = CliLevel::Full;
    let ids = app.spawn_tasks(vec![], &p).unwrap();
    assert!(ids.is_empty());
    assert_eq!(app.active_ws().unwrap().main_tab, MainTab::Tasks, "the runner was made through the port and the Tasks tab is shown");
}

#[test]
fn the_agents_a_task_may_use_come_from_the_port_with_the_built_in_assistant_first() {
    let (cx, _base, p) = world("agents");
    let app = IdeApp::new(&cx);
    let agents = app.task_agents(&p);
    assert_eq!(agents[0], ("builtin".to_string(), String::new()));
    assert_eq!(agents.len(), 1 + p.agents_cfg().all().len(), "then the external agents the port's configuration lists");
}

#[test]
fn a_file_opens_in_the_editor_through_the_ports_editor_and_a_refusal_leaves_it_closed() {
    let (_cx, d, p, mut app) = opened("openfile");
    app.open_file("notes.txt", Some(1), &p);
    {
        let w = app.active_ws().unwrap();
        assert_eq!(w.main_tab, MainTab::Editor);
        assert_eq!(w.editor.path().map(|x| std::fs::canonicalize(x).unwrap()), Some(std::fs::canonicalize(d.join("notes.txt")).unwrap()));
    }
    let (_cx2, _d2, mut p2, mut app2) = opened("openfile-refused");
    p2.base.policy.fs_read = vec!["/nowhere".into()];
    app2.open_file("notes.txt", None, &p2);
    assert!(app2.active_ws().unwrap().editor.path().is_none(), "the editor's port refused the read");
}

#[test]
fn a_board_row_opens_its_file_at_the_line_through_the_port() {
    let (_cx, d, p, mut app) = opened("board");
    app.handle_board_act(BoardAct::Open("notes.txt".into(), 2), &p);
    let w = app.active_ws().unwrap();
    assert_eq!(w.editor.path().map(|x| std::fs::canonicalize(x).unwrap()), Some(std::fs::canonicalize(d.join("notes.txt")).unwrap()));
}

#[test]
fn running_the_tests_without_full_permission_opens_the_problems_tab_and_says_why() {
    let (_cx, _d, mut p, mut app) = opened("tests");
    p.base.policy.cli = CliLevel::Restricted;
    app.run_tests(&p);
    let w = app.active_ws().unwrap();
    assert_eq!(w.bottom_tab, BTab::Problems);
    assert!(w.prefs.bottom_open);
}

#[test]
fn the_docked_preview_gets_events_through_the_port_and_its_close_button_never_reaches_it() {
    let (cx, _base, p) = world("preview");
    let mut app = IdeApp::new(&cx);
    app.dock_preview(Box::new(EditApp::with_port(&*p.edit_port())));
    assert!(app.has_preview());
    assert!(!app.preview_event(&Event::Key(Key::Char('x')), &p), "the fake preview answers nothing, so the editor keeps the key");
    assert_eq!(p.seen().preview_events.len(), 1);
    assert!(app.preview_event(&Event::AreaAt(CLOSE, 0.0, 0.0), &p));
    assert!(!app.has_preview());
    assert_eq!(p.seen().preview_events.len(), 1, "Close is the IDE's own button");
}

#[test]
fn the_shell_context_is_itself_a_port_so_the_entry_points_pass_it_unchanged() {
    let (cx, _base, p) = world("cxport");
    let app = IdeApp::new(&cx);
    let port: &dyn IdePortMore = &cx;
    assert_eq!(port.user(), "root");
    port.audit("ide.more.test", "one");
    assert!(port.audit_recent(5).iter().any(|l| l.contains("ide.more.test")));
    assert_eq!(app.default_parent(port).is_absolute(), app.default_parent(&p).is_absolute());
    assert_eq!(app.task_agents(port).first().map(|a| a.0.as_str()), Some("builtin"));
}

#[test]
#[should_panic(expected = "did not give the fake an agent")]
fn a_fake_port_never_falls_back_to_the_real_agent() {
    let (_cx, _base, _p) = world("noagent");
    let dir = temp_dir("idemore-noagent-2");
    let store = Arc::new(std::sync::Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    let bare = FakeIdeMore::new(FakeIdePort::new("ada", Role::Admin, &dir, Arc::new(iyakki_core_fake::FakeCore::new()) as Arc<dyn Core>, iyakki_agent_api::SettingsRef::of_store(&store)));
    let _ = bare.agent();
}

#[test]
fn the_platform_panel_opens_through_the_port_with_the_ports_platform_services() {
    let (cx, _base, mut p) = world("platform");
    p.base = p.base.with_platform(CxIde(&cx).platform_services());
    let mut app = IdeApp::new(&cx);
    app.open_platform(0, false, &p);
    assert_eq!(p.seen().platform_panels, 1, "the panel was built by the port, once");
    app.open_platform(0, true, &p);
    assert_eq!(p.seen().platform_panels, 2);
}

#[test]
fn the_cluster_switcher_comes_from_the_port_and_a_fake_one_has_no_cluster_to_switch_to() {
    let (_cx, _base, p) = world("clusterhost");
    let h = p.cluster_host(5000, "Shop");
    assert_eq!(p.seen().cluster_hosts, vec![(5000, "Shop".to_string())]);
    drop(h);
}

#[test]
fn the_shell_context_builds_the_cluster_switcher_and_hands_out_itself_as_the_git_port() {
    let (cx, _base, _p) = world("clusterreal");
    let port: &dyn IdePortMore = &cx;
    let _h = port.cluster_host(5000, "Shop");
    assert_eq!(iyakki_tile_git::GitPort::user(port.git_port()), "root");
}

#[test]
#[should_panic(expected = "the fake has no Git port")]
fn a_fake_port_has_no_git_port_and_says_so() {
    let (_cx, _base, p) = world("nogit");
    let _ = p.git_port();
}

#[test]
fn the_chat_pane_gets_its_events_through_the_port() {
    let (_cx, _base, p) = world("chathandle");
    let mut chat = super::chat::ChatApp::new();
    assert!(matches!(p.chat_handle(&mut chat, &Event::Tick), super::Flow::Stay));
    assert!(matches!(p.chat_handle(&mut chat, &Event::Key(Key::Esc)), super::Flow::Stay));
    assert_eq!(p.seen().chat_events.len(), 2);
    assert!(p.seen().chat_events[0].contains("Tick"), "{:?}", p.seen().chat_events);
}

#[test]
fn the_browser_reader_is_driven_through_the_port_forwarders() {
    let (cx, _base, p) = world("reader");
    let mut reader = super::browser::BrowserApp::new_embedded(&cx);
    p.reader_open_url(&mut reader, "https://example.org/");
    p.reader_reload(&mut reader);
    p.reader_tick(&mut reader);
    assert!(matches!(p.reader_handle(&mut reader, &Event::Scroll(3)), super::Flow::Stay));
    let seen = p.seen();
    assert_eq!(seen.reader_urls, vec!["https://example.org/".to_string()]);
    assert_eq!((seen.reader_reloads, seen.reader_ticks), (1, 1));
    assert_eq!(seen.reader_events.len(), 1);
}

#[test]
fn the_shell_context_forwards_the_reader_calls_to_a_real_reader() {
    let (cx, _base, _p) = world("readerreal");
    let port: &dyn IdePortMore = &cx;
    let mut reader = port.reader_new();
    port.reader_tick(&mut reader);
    let _ = port.reader_handle(&mut reader, &Event::Tick);
    assert!(reader.current_url().is_none(), "a fresh embedded reader shows no page");
}

#[test]
#[should_panic(expected = "the fake has no browser reader")]
fn a_fake_port_builds_no_browser_reader() {
    let (_cx, _base, p) = world("noreader");
    let _ = p.reader_new();
}

// ---- the SDK Board app as the IDE's Board tab (F-SDK-3100)

fn opened_with_sdk_board(tag: &str) -> (AppCx, PathBuf, FakeIdeMore, IdeApp) {
    let (cx, base, p) = world(tag);
    let p = p.with_board_sdk();
    let mut app = IdeApp::new(&cx);
    let d = project(&base, "alpha");
    app.add_and_open("Alpha", &d, &p).unwrap();
    (cx, d, p, app)
}

fn link_of(app: &IdeApp) -> Arc<super::board_host::HostLink> {
    let root = app.active_ws().unwrap().root();
    super::board_host::lookup(&root).expect("the workspace is registered as the board's host")
}

/// KI-36201 (test first): the Board is a tab of the IDE, so its chat tools are the IDE's to offer: the open workspace's SDK Board, once it has had its first tick, and a call
/// reaches it; without the choice of the SDK Board the IDE offers none.
#[test]
fn the_ide_offers_the_chat_tools_of_its_board_tab_and_runs_a_call_in_it() {
    use crate::apps::App as _;
    let (cx, _d, _p, mut app) = opened_with_sdk_board("sdkboard-tools");
    assert!(app.app_tools().is_empty(), "the Board has no person behind it before its first tick");
    // the real port forwards the tick to the child, which binds it to the person's ports (the fake port forwards nothing)
    app.active_mut().unwrap().board_sdk.as_mut().unwrap().handle(&Event::Tick, &cx);
    let names: Vec<String> = app.app_tools().iter().map(|(_, t)| t.name.clone()).collect();
    for n in ["board_view_status", "board_view_filter", "board_read_again", "board_undo"] {
        assert!(names.iter().any(|x| x == n), "{n} is offered: {names:?}");
    }
    assert!(app.app_tools().iter().all(|(id, _)| *id == iyakki_app_board::ID));
    assert!(app.run_app_tool("board_view_status", "{}").is_ok());
    assert!(app.run_app_tool("no_such_tool", "{}").is_err());
    let (_cx, _d, _p, plain) = opened("sdkboard-tools-off");
    assert!(plain.app_tools().is_empty());
}

#[test]
fn without_the_choice_the_board_tab_is_the_usual_one_and_nothing_is_registered() {
    let (_cx, _d, _p, app) = opened("sdkboard-off");
    let w = app.active_ws().unwrap();
    assert!(w.board_sdk.is_none() && w.board_host.is_none());
    assert!(super::board_host::lookup(&w.root()).is_none());
}

#[test]
fn with_the_choice_the_workspace_hosts_the_sdk_board_and_closing_it_ends_the_registration() {
    let (_cx, _d, p, mut app) = opened_with_sdk_board("sdkboard-on");
    let root = app.active_ws().unwrap().root();
    assert!(app.active_ws().unwrap().board_sdk.is_some());
    assert!(super::board_host::lookup(&root).is_some());
    app.close_ws(0, &p);
    assert!(super::board_host::lookup(&root).is_none(), "the host is gone with the workspace");
}

#[test]
fn what_the_sdk_board_hands_off_is_done_as_the_usual_board_tab_does_it() {
    use iyakki_ui_sdk::board::HostAct;
    let (_cx, d, p, mut app) = opened_with_sdk_board("sdkboard-acts");
    app.show_main(MainTab::Board);
    let link = link_of(&app);
    link.push(HostAct::OpenFile("notes.txt".into(), 2));
    app.board_sdk_event(&Event::Tick, &p);
    let w = app.active_ws().unwrap();
    assert_eq!(w.editor.path().map(|x| std::fs::canonicalize(x).unwrap()), Some(std::fs::canonicalize(d.join("notes.txt")).unwrap()), "open at a line");
    assert_eq!(w.main_tab, MainTab::Editor, "the file is in the editor tab");
    app.show_main(MainTab::Board);
    link.push(HostAct::FullScreen);
    app.board_sdk_event(&Event::Tick, &p);
    assert!(app.active_ws().unwrap().board_full, "full screen toggled");
    link.push(HostAct::Close);
    app.board_sdk_event(&Event::Tick, &p);
    let w = app.active_ws().unwrap();
    assert!(!w.board_full && w.main_tab == MainTab::Editor, "closed");
    assert!(link.take().is_empty(), "the queue was taken");
}

/// F-SDK-966: a real workspace is read-only when another session holds it; the IDE tells the hosted Board app, so the app refuses and draws it.
#[test]
fn a_workspace_the_ide_holds_read_only_tells_the_hosted_board_so_and_a_taken_over_one_tells_it_again() {
    let (_cx, _d, p, mut app) = opened_with_sdk_board("sdkboard-ro");
    app.show_main(MainTab::Board);
    let link = link_of(&app);
    app.board_sdk_event(&Event::Tick, &p);
    assert!(!link.read_only(), "a workspace this session holds is writable");
    app.active_mut().unwrap().ro = Some(iyakki_shared::workspace::LockInfo { user: "other".into(), session: "elsewhere".into(), pid: 1, host: "h".into(), time: 0, opened: 0, epoch: String::new() });
    app.board_sdk_event(&Event::Tick, &p);
    assert!(link.read_only(), "held by another session: read-only");
    app.active_mut().unwrap().ro = None;
    app.board_sdk_event(&Event::Tick, &p);
    assert!(!link.read_only(), "taken over: writable again");
}

/// KI-49811 (test first): an agent the Board asked for that cannot start is said to the Board in words, and rows the IDE does not know say so too (the Board used to
/// hear nothing after "Asked the IDE to start agents").
#[test]
fn an_agent_that_cannot_start_is_said_to_the_board_in_words_instead_of_nothing() {
    use iyakki_ui_sdk::board::HostAct;
    let (cx, base, p) = world("sdkboard-assign-says");
    let p = p.with_board_sdk();
    let mut app = IdeApp::new(&cx);
    let d = project_with_rows(&base, "alpha", Some(2));
    app.add_and_open("Alpha", &d, &p).unwrap();
    app.show_main(MainTab::Board);
    let link = link_of(&app);
    link.push(HostAct::AssignTo(vec!["F-NOT-ON-THE-BOARD".into()], String::new()));
    app.board_sdk_event(&Event::Tick, &p);
    let (said, ok) = link.take_said().expect("the Board is told why nothing started");
    assert!(!ok && said.contains("not on the board"), "{said}");
    // a workspace another session holds refuses, and the refusal's words reach the Board
    let row = "F-ALPHA-00".to_string();
    app.active_mut().unwrap().ro = Some(iyakki_shared::workspace::LockInfo { user: "other".into(), session: "elsewhere".into(), pid: 1, host: "h".into(), time: 0, opened: 0, epoch: String::new() });
    link.push(HostAct::AssignTo(vec![row], String::new()));
    app.board_sdk_event(&Event::Tick, &p);
    let (said, ok) = link.take_said().expect("a refusal is said");
    assert!(!ok && said.contains("Read-only"), "{said}");
    assert!(link.take_said().is_none());
}

#[test]
fn the_sdk_board_gets_ticks_always_and_other_events_only_while_the_board_tab_shows() {
    let (_cx, _d, p, mut app) = opened_with_sdk_board("sdkboard-events");
    app.show_main(MainTab::Editor);
    assert!(!app.board_sdk_event(&Event::Key(Key::Down), &p), "not the board's tab: the key is the editor's");
    assert!(p.seen().preview_events.is_empty());
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(p.seen().preview_events.len(), 1, "a tick always reaches the app, so it polls its port");
    app.show_main(MainTab::Board);
    app.board_sdk_event(&Event::MouseMove(10, 10), &p);
    assert_eq!(p.seen().preview_events.len(), 2, "on the board's tab the events go to the app");
}

#[test]
fn the_sdk_board_draws_in_the_board_tab_instead_of_the_usual_one() {
    let (_cx, _d, p, mut app) = opened_with_sdk_board("sdkboard-draw");
    app.show_main(MainTab::Board);
    let mut g = crate::gfx::Gfx::new(1280, 720);
    app.render_ide(&mut g, crate::ui::R::new(0.0, 0.0, 1280.0, 674.0), 1.0, &p, 0);
    assert!(p.seen().preview_renders >= 1, "the embedded app was drawn");
}

#[test]
fn the_auto_assign_setting_and_an_agents_control_from_the_sdk_board_reach_the_ides_task_manager() {
    use iyakki_ui_sdk::board::HostAct;
    let (_cx, _d, p, mut app) = opened_with_sdk_board("sdkboard-agents");
    app.show_main(MainTab::Board);
    let link = link_of(&app);
    link.push(HostAct::AutoAssign("ask".into()));
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(app.active_ws().unwrap().board.ext.auto, iyakki_shared::tasks::AutoAssign::Ask);
    link.push(HostAct::AutoAssign("on".into()));
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(app.active_ws().unwrap().board.ext.auto, iyakki_shared::tasks::AutoAssign::On);
    link.push(HostAct::AutoAssign("whatever".into()));
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(app.active_ws().unwrap().board.ext.auto, iyakki_shared::tasks::AutoAssign::Off, "an unknown word turns it off rather than on");
    // an agent that is not there is the IDE's own refusal in its status line, not a crash
    link.push(HostAct::AgentCmd("nobody".into(), 'p'));
    app.board_sdk_event(&Event::Tick, &p);
    assert!(app.active_ws().is_some());
}

// F-SDK-6200: the row the SDK board opened becomes the selected row of the IDE's own board model, which the Board tab's context menu
// ("Run selected row as a task") and the key shortcuts read. To remove: delete this test, `HostAct::Select` and its arm in `ide.rs`.
#[test]
fn the_row_the_sdk_board_opened_is_the_row_the_ides_board_menu_and_keys_act_on() {
    use iyakki_ui_sdk::board::HostAct;
    let (cx, base, p) = world("sdkboard-select");
    let p = p.with_board_sdk();
    let mut app = IdeApp::new(&cx);
    let d = project(&base, "alpha");
    std::fs::write(d.join("FEATURES.md"), "<!-- summary:start -->done 0 \u{b7} partial 0 \u{b7} planned 2 \u{b7} blocked 0 \u{b7} deprecated 0 \u{b7} total 2<!-- summary:end -->\n\n| ID | Feature | Phase | Status | Pri | Progress | Tests | Depends | Notes |\n|---|---|---|---|---|---|---|---|---|\n| F-A-01 | First | P1 | planned | P0 | 0% | \u{2014} |  |  |\n| F-A-02 | Second | P1 | planned | P0 | 0% | \u{2014} |  |  |\n").unwrap();
    app.add_and_open("Alpha", &d, &p).unwrap();
    app.show_main(MainTab::Board);
    let link = link_of(&app);
    assert_ne!(app.active_ws().unwrap().board.selected().map(|f| f.id), Some("F-A-02".to_string()), "the first row is the start");
    link.push(HostAct::Select("F-A-02".into()));
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(app.active_ws().unwrap().board.selected().map(|f| f.id), Some("F-A-02".to_string()));
    // a row the board does not have changes nothing
    link.push(HostAct::Select("F-NOPE".into()));
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(app.active_ws().unwrap().board.selected().map(|f| f.id), Some("F-A-02".to_string()));
}

// F-SDK-6202: the IDE tells the host link its current auto-assign setting on every beat, so the SDK board's policy button shows it.
// To remove: delete this test and the `set_policy` call in `board_sdk_event`.
#[test]
fn the_ide_tells_the_sdk_board_its_current_auto_assign_setting_on_every_beat() {
    use iyakki_ui_sdk::board::HostAct;
    let (_cx, _d, p, mut app) = opened_with_sdk_board("sdkboard-policy");
    let link = link_of(&app);
    assert_eq!(link.policy(), None, "nothing said before the first beat");
    app.board_sdk_event(&Event::Tick, &p);
    assert!(matches!(link.policy().as_deref(), Some("ask" | "auto" | "leave")), "the first beat says it: {:?}", link.policy());
    link.push(HostAct::AutoAssign("on".into()));
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(link.policy().as_deref(), Some("auto"));
    link.push(HostAct::AutoAssign("ask".into()));
    app.board_sdk_event(&Event::Tick, &p);
    assert_eq!(link.policy().as_deref(), Some("ask"));
}

// ---- the Features tab inside the IDE's own tab row (F-IDE-90), written before the tab

fn opened_with_features(tag: &str) -> (AppCx, PathBuf, FakeIdeMore, IdeApp) {
    let (cx, base, p) = world(tag);
    let p = p.with_features_tab();
    let mut app = IdeApp::new(&cx);
    let d = project(&base, "alpha");
    app.add_and_open("Alpha", &d, &p).unwrap();
    (cx, d, p, app)
}

#[test]
fn a_port_that_does_not_offer_the_features_tab_has_no_app_and_the_strip_is_the_seven_tabs() {
    let (_cx, _d, p, mut app) = opened("features-off");
    assert!(app.active_ws().unwrap().features.is_none());
    app.show_main(MainTab::Features);
    assert!(!app.features_sdk_event(&Event::Tick, &p), "nothing hosted, nothing taken");
    assert_eq!(MainTab::ALL.len(), 7, "the seven tabs the goldens know");
}

#[test]
fn the_features_app_is_made_when_its_tab_is_first_shown_and_only_then_gets_the_events() {
    let (_cx, _d, p, mut app) = opened_with_features("features-on");
    assert!(app.active_ws().unwrap().features.is_none(), "nothing is made before the tab is shown");
    assert!(!app.features_sdk_event(&Event::Key(Key::Down), &p), "not the Features tab: the key is the editor's");
    app.show_main(MainTab::Features);
    IdeApp::ensure_features(app.active_mut().unwrap(), &p);
    assert!(app.active_ws().unwrap().features.is_some());
    app.features_sdk_event(&Event::MouseMove(10, 10), &p);
    assert!(!p.seen().preview_events.is_empty(), "on the tab the events go to the app");
    assert_eq!(app.active_ws().unwrap().owner(), Owner::Features);
}

#[test]
fn the_features_tab_has_its_own_click_id_after_the_seven_and_shows_in_the_strip_only_when_offered() {
    let (_cx, _d, p, mut app) = opened_with_features("features-click");
    assert!(app.own_event(&Event::Tab(super::ide::T_MAIN + MainTab::ALL.len()), &p));
    assert_eq!(app.active_ws().unwrap().main_tab, MainTab::Features);
    assert!(app.own_event(&Event::Tab(super::ide::T_MAIN), &p));
    assert_eq!(app.active_ws().unwrap().main_tab, MainTab::Editor);
}

// F-IDE-96: Hands-off from the AI IDE's workspace menu (the top bar's ⋯), written first.
#[test]
fn the_workspace_menu_offers_the_strategy_where_the_features_tab_is_and_it_goes_to_the_chat_not_the_features_tab() {
    let (_cx, _d, p, mut app) = opened_with_features("handsoff-menu");
    let mut g = crate::gfx::Gfx::new(1280, 720);
    app.render_ide(&mut g, crate::ui::R::new(0.0, 0.0, 1280.0, 674.0), 1.0, &p, 0);
    let entry = app.top_overflow.iter().find(|o| o.0.starts_with("Strategy")).cloned().expect("the menu has a Strategy entry");
    assert_eq!(entry.1, 23);
    // D-IDE-STRATEGY-1: Hands-off left the Features tab; the entry goes to the chat's Strategy picker
    assert!(app.own_event(&Event::Tab(super::ide::T_TOP + entry.1), &p));
    assert_ne!(app.active_ws().unwrap().main_tab, MainTab::Features);
    assert!(!p.seen().preview_events.iter().any(|e| e == "send Row(2)"), "{:?}", p.seen().preview_events);
}

#[test]
fn a_port_without_the_features_tab_has_no_hands_off_entry_in_the_menu() {
    let (_cx, _d, p, mut app) = opened("handsoff-menu-off");
    let mut g = crate::gfx::Gfx::new(1280, 720);
    app.render_ide(&mut g, crate::ui::R::new(0.0, 0.0, 1280.0, 674.0), 1.0, &p, 0);
    assert!(!app.top_overflow.iter().any(|o| o.0.starts_with("Strategy")), "{:?}", app.top_overflow);
    assert!(app.own_event(&Event::Tab(super::ide::T_TOP + 23), &p), "the number is the IDE's own and changes nothing here");
    assert_ne!(app.active_ws().unwrap().main_tab, MainTab::Features);
}

// F-IDE-101: a workspace asked for from the Features tab's picker is opened or switched to, written first.
#[test]
fn a_folder_asked_for_by_the_features_picker_is_switched_to_when_open_and_opened_when_known() {
    let (_cx, base, p) = world("picker-open");
    let p = p.with_features_tab();
    let mut app = IdeApp::new(&_cx);
    let (a, b) = (project(&base, "alpha"), project(&base, "beta"));
    app.add_and_open("Alpha", &a, &p).unwrap();
    app.add_and_open("Beta", &b, &p).unwrap();
    assert_eq!(app.active_ws().unwrap().root(), std::fs::canonicalize(&b).unwrap());
    // alpha is open: the request switches to it and opens no second window of it
    app.open_folder(&a, &p).unwrap();
    assert_eq!(app.active_ws().unwrap().root(), std::fs::canonicalize(&a).unwrap());
    assert_eq!(app.ws.len(), 2, "no second copy of an open workspace");
    // a workspace of the person's list that is not open (closed since) is opened
    let c = project(&base, "gamma");
    app.reg.add("Gamma", &std::fs::canonicalize(&c).unwrap()).unwrap();
    app.open_folder(&c, &p).unwrap();
    assert_eq!(app.active_ws().unwrap().root(), std::fs::canonicalize(&c).unwrap());
    assert_eq!(app.ws.len(), 3);
}

#[test]
fn a_folder_outside_the_persons_file_rules_or_a_made_up_one_is_refused_in_words_and_opens_nothing() {
    let (_cx, base, p) = world("picker-refuse");
    let p = p.with_features_tab();
    let mut app = IdeApp::new(&_cx);
    let a = project(&base, "alpha");
    app.add_and_open("Alpha", &a, &p).unwrap();
    let outside = crate::apps::tests::temp_dir("picker-outside");
    let e = app.open_folder(&outside, &p).unwrap_err();
    assert!(e.contains("outside the folders your account may read"), "{e}");
    assert!(app.open_folder(&base.join("no-such-folder"), &p).is_err());
    assert_eq!(app.ws.len(), 1);
}

#[test]
fn the_request_of_the_features_app_to_open_a_workspace_is_taken_by_the_ide_not_passed_to_the_shell() {
    let (_cx, base, p) = world("picker-request");
    let p = p.with_features_tab();
    let mut app = IdeApp::new(&_cx);
    let (a, b) = (project(&base, "alpha"), project(&base, "beta"));
    app.add_and_open("Alpha", &a, &p).unwrap();
    app.add_and_open("Beta", &b, &p).unwrap();
    assert!(app.take_ide_request(("ide.workspace".into(), a.to_string_lossy().into_owned()), &p), "the IDE's own request");
    assert_eq!(app.active_ws().unwrap().root(), std::fs::canonicalize(&a).unwrap());
    assert!(!app.take_ide_request(("browser".into(), "https://example.org".into()), &p), "any other request goes on to the shell");
}

// F-IDE-108: the Board tab lists the runs of the person's OTHER workspaces, read only, from the port's ledger.
fn run_of(id: &str, ws: &str, state: &str, waits: &str) -> iyakki_ui_sdk::work::WorkRun {
    iyakki_ui_sdk::work::WorkRun { id: id.into(), workspace: ws.into(), title: format!("title {id}"), state: state.into(), waits_for: waits.into(), pct: 0, paused: false }
}

#[test]
fn the_board_tab_lists_the_runs_of_other_workspaces_waiting_first_and_leaves_out_the_open_workspaces_own() {
    let (cx, base, p) = world("board-runs");
    let p = p.with_runs(vec![run_of("task-1", "site", "running", ""), run_of("task-2", "docs", "needs approval", "Run the build?"), run_of("task-3", "alpha", "running", "")]);
    let mut app = IdeApp::new(&cx);
    app.add_and_open("Alpha", &project(&base, "alpha"), &p).unwrap();
    let (heading, lines) = app.board_runs(&p, 1);
    assert_eq!(heading, "Other workspaces: 2 runs, 1 waiting for you");
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("docs: title task-2 (needs approval)") && lines[0].contains("Run the build?"), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("task-3")), "the open workspace's own run is the Board's: {lines:?}");
    // the Board stays what it was: the list changed nothing and asked nothing
    assert_eq!(app.active_ws().unwrap().meta.name, "Alpha");
}

// F-IDE-108: the SDK board choice of the Board tab makes room for the same strip (red before: it got the whole area)
#[test]
fn the_sdk_board_gives_up_room_for_the_other_workspaces_runs_and_has_the_whole_area_when_there_are_none() {
    let (cx, base, p) = world("board-runs-sdk");
    let p = p.with_board_sdk().with_runs(vec![run_of("task-2", "docs", "needs approval", "Run the build?")]);
    let mut app = IdeApp::new(&cx);
    app.add_and_open("Alpha", &project(&base, "alpha"), &p).unwrap();
    app.show_main(MainTab::Board);
    let mut g = crate::gfx::Gfx::new(1280, 720);
    app.render_ide(&mut g, crate::ui::R::new(0.0, 0.0, 1280.0, 674.0), 1.0, &p, 1);
    // the ledger is read at the first frame, the next frame has the strip
    app.render_ide(&mut g, crate::ui::R::new(0.0, 0.0, 1280.0, 674.0), 1.0, &p, 2);
    let with_runs = *p.seen().preview_heights.last().expect("drawn");
    let (cx2, base2, q) = world("board-runs-sdk-none");
    let q = q.with_board_sdk();
    let mut app2 = IdeApp::new(&cx2);
    app2.add_and_open("Alpha", &project(&base2, "alpha"), &q).unwrap();
    app2.show_main(MainTab::Board);
    app2.render_ide(&mut g, crate::ui::R::new(0.0, 0.0, 1280.0, 674.0), 1.0, &q, 1);
    let without = *q.seen().preview_heights.last().expect("drawn");
    assert!(with_runs < without - 10.0, "the strip takes room: {with_runs} vs {without}");
}

#[test]
fn a_port_without_a_ledger_and_a_workspace_with_no_other_runs_add_nothing_to_the_board_tab() {
    let (cx, base, p) = world("board-runs-none");
    let mut app = IdeApp::new(&cx);
    app.add_and_open("Alpha", &project(&base, "alpha"), &p).unwrap();
    assert_eq!(app.board_runs(&p, 1), (String::new(), vec![]), "this port has no ledger");
    let p2 = p.with_runs(vec![run_of("task-3", "alpha", "running", "")]);
    // the same open workspace, now over a port that has a ledger with only its own run
    assert_eq!(app.board_runs(&p2, 1), (String::new(), vec![]), "only its own run: nothing about others");
}

/// KI-42401 (F-SDK-3101, test first): the IDE answered a pointer move itself and went no further, so the SDK Board in its Board tab never saw the pointer
/// (no hover line on a node), and a pinch or a sideways notch was not in the pane's list of events. Through the IDE's own `handle`, as the shell gives them.
#[test]
fn the_board_tab_is_told_the_pointer_a_pinch_and_a_sideways_notch_by_the_ides_own_handle() {
    use super::embed::Embedded;
    use super::embed::tests::Rec;
    use crate::apps::App as _;
    let (cx, _d, _p, mut app) = opened_with_sdk_board("sdkboard-gestures");
    let log = Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let mut e = Embedded::new(Box::new(Rec(log.clone())));
        e.set_rect_for_test(crate::ui::R::new(100.0, 100.0, 600.0, 400.0));
        app.active_mut().unwrap().board_sdk = Some(e);
    }
    app.show_main(MainTab::Board);
    app.handle(&Event::MouseMove(200, 200), &cx);
    app.handle(&Event::Pinch { scale_milli: 1800, x: 300, y: 300 }, &cx);
    app.handle(&Event::PinchEnd { scale_milli: 1800 }, &cx);
    app.handle(&Event::ScrollX(1), &cx);
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen, ["MouseMove(200, 200)", "Pinch { scale_milli: 1800, x: 300, y: 300 }", "PinchEnd { scale_milli: 1800 }", "ScrollX(1)"], "the Board tab was told, in order: {seen:?}");
    // on another tab the pointer is the editor's, not the board's
    app.show_main(MainTab::Editor);
    log.lock().unwrap().clear();
    app.handle(&Event::MouseMove(200, 200), &cx);
    assert!(log.lock().unwrap().is_empty());
}

// KI-41400: BOARD in the AI IDE is a tab of the IDE, so the shell asked the IDE (not the Board) whether the mouse's drag is a finger's, and the IDE said no
// (and gave no finger to the tab). On the Board tab with the SDK Board the IDE now says what the Board says; on another tab it says no.
#[test]
fn on_the_sdk_boards_tab_the_ide_takes_the_mouse_drag_as_a_finger_and_gives_it_to_the_board_ki_41400() {
    use super::App;
    let (_cx, _d, p, mut app) = opened_with_sdk_board("sdkboard-drag");
    app.show_main(MainTab::Editor);
    assert!(!app.wants_mouse_drag() && !app.wants_touch(), "the editor's tab has no graph to drag");
    app.show_main(MainTab::Board);
    assert!(app.wants_mouse_drag() && app.wants_touch(), "the Board's graph is dragged by the mouse as by a finger");
    app.board_sdk_event(&Event::Touch(crate::ui::TouchPhase::Down, 300, 300), &p);
    assert!(p.seen().preview_events.iter().any(|e| e.contains("Touch")), "the finger reaches the board: {:?}", p.seen().preview_events);
}

// ---- KI-45520 / KI-48260 (the third try): the Board tab follows the workspace that is open, through a whole sequence

/// A project folder with `n` rows in its FEATURES.md (none when `n` is 0 and `file` is false).
fn project_with_rows(base: &Path, name: &str, rows: Option<usize>) -> PathBuf {
    let d = project(base, name);
    if let Some(n) = rows {
        let mut t = String::from("# Board\n\n| ID | Feature | Phase | Status | Priority | Notes |\n|---|---|---|---|---|---|\n");
        for i in 0..n {
            t.push_str(&format!("| F-{}-{i:02} | Row {i} | P1 | planned | P1 | |\n", name.to_uppercase()));
        }
        std::fs::write(d.join("FEATURES.md"), t).unwrap();
    }
    d
}

/// What the open workspace's Board says it shows: after a tick it has bound and read (the fake port forwards nothing, so the test ticks the child).
fn board_says(app: &mut IdeApp, cx: &AppCx) -> String {
    use crate::apps::App as _;
    let b = app.active_mut().unwrap().board_sdk.as_mut().expect("this workspace hosts the SDK Board");
    b.handle(&Event::Tick, cx);
    b.handle(&Event::Tick, cx);
    app.run_app_tool("board_view_status", "{}").unwrap()
}

/// The person opens A (many rows), then B (4 rows), then C (no file), then goes back to A and B, in one IDE that is never rebuilt, and presses Refresh on the way: every
/// switch shows the rows of that workspace only; C says it has no file.
#[test]
fn the_board_tab_follows_each_switch_of_workspace_in_one_ide_and_refresh_keeps_it() {
    use crate::apps::App as _;
    let (cx, base, p) = world("sdkboard-sequence");
    let p = p.with_board_sdk();
    let mut app = IdeApp::new(&cx);
    let a = project_with_rows(&base, "alpha", Some(30));
    let b = project_with_rows(&base, "beta", Some(4));
    let c = project_with_rows(&base, "empty", None);
    for (n, d) in [("Alpha", &a), ("Beta", &b), ("Empty", &c)] {
        app.add_and_open(n, d, &p).unwrap();
    }
    let idx = |name: &str, app: &IdeApp| app.ws.iter().position(|w| w.meta.name == name).unwrap();
    // the three tiles were made while A was the open one (the person opened them one after another): each still reads its own folder
    for (name, want) in [("Alpha", "30 of 30 rows"), ("Beta", "4 of 4 rows")] {
        let i = idx(name, &app);
        app.activate(i, &p);
        let said = board_says(&mut app, &cx);
        assert!(said.contains(want), "{name}: {said}");
    }
    let i = idx("Empty", &app);
    app.activate(i, &p);
    let said = board_says(&mut app, &cx);
    assert!(said.contains("0 of 0 rows"), "an empty folder shows no rows: {said}");
    assert!(said.contains("no features file"), "and says why: {said}");
    // back and forth, with Refresh in between
    for (name, want) in [("Alpha", "30 of 30 rows"), ("Beta", "4 of 4 rows"), ("Alpha", "30 of 30 rows"), ("Empty", "0 of 0 rows"), ("Beta", "4 of 4 rows")] {
        let i = idx(name, &app);
        app.activate(i, &p);
        let _ = app.run_app_tool("board_read_again", "{}"); // an empty folder says so
        let said = board_says(&mut app, &cx);
        assert!(said.contains(want), "{name} after a refresh: {said}");
    }
}

/// The Board tile of a workspace is made for that folder even when something takes the tile's request slot first (the shell's `take_jump` runs on the same tile every
/// heartbeat): the slot must not carry the folder.
#[test]
fn the_board_tile_keeps_its_folder_when_the_shell_polls_for_a_jump_before_the_first_tick() {
    let (cx, base, p) = world("sdkboard-poll");
    let p = p.with_board_sdk();
    let mut app = IdeApp::new(&cx);
    let a = project_with_rows(&base, "alpha", Some(30));
    let b = project_with_rows(&base, "beta", Some(4));
    app.add_and_open("Alpha", &a, &p).unwrap();
    app.add_and_open("Beta", &b, &p).unwrap();
    for w in app.ws.iter_mut() {
        let t = w.board_sdk.as_mut().unwrap();
        let _ = t.take_request();
    }
    let said = board_says(&mut app, &cx);
    assert!(said.contains("4 of 4 rows"), "{said}");
    let i = app.ws.iter().position(|w| w.meta.name == "Alpha").unwrap();
    app.activate(i, &p);
    let said = board_says(&mut app, &cx);
    assert!(said.contains("30 of 30 rows"), "{said}");
}
