//! Test 70 lane 0 (2026-12-15): chat tools of SDK apps run over the REAL stores and the REAL machine of the core (the usage log, the calendar store, /proc, the git program in a
//! repository made for the test, the developer tools' own engines) and not over an in-memory port.
//! Not covered: a model choosing the tools, a card on a screen, a real host on the network, real hardware.
//! To remove: delete this file and its `mod` line.

use std::sync::Arc;

use iyakki_core_api::Core as _;
use iyakki_shared::agent::Tools as _;
use super::conformance_real::cx;
use super::AppCx;

struct NoTools;
impl iyakki_shared::agent::Tools for NoTools {
    fn defs(&self) -> Vec<iyakki_agent::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

fn real_cx(tag: &str) -> AppCx {
    let mut cx = cx(tag);
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)));
    cx
}

// ---- F-SDK-220: the USAGE tools over the real usage log

#[test]
fn the_usage_tools_report_what_the_real_usage_log_holds_for_the_person_and_for_everyone() {
    let cx = real_cx("t70-usage");
    let user = cx.session.user.clone();
    let svc = iyakki_agent::services::Services::from_handle(&cx.services);
    let now = iyakki_clock::now_unix();
    svc.usage.record_at(now - 600, &user, "test-provider", "model-a", 1200, 800);
    svc.usage.record_at(now - 300, &user, "test-provider", "model-a", 800, 200);
    svc.usage.record_at(now - 200, "somebody-else", "test-provider", "model-b", 50_000, 10_000);
    let mut app = iyakki_app_usage::UsageApp::new(Box::new(super::sdk_apps::CoreUsagePort::of(&cx, &user)));
    let mine = app.run_tool("usage_report", r#"{"range":"day","scope":"mine"}"#).unwrap();
    assert!(mine.contains("for you: 2 calls") && mine.contains("model-a") && !mine.contains("model-b"), "{mine}");
    let all = app.run_tool("usage_report", r#"{"range":"week","scope":"everyone"}"#).unwrap();
    assert!(all.contains("for everyone: 3 calls") && all.contains("model-a") && all.contains("model-b"), "{all}");
    assert!(app.run_tool("usage_report", r#"{"range":"fortnight"}"#).is_err());
    assert!(app.run_tool("usage_view_set", r#"{"range":"month","scope":"everyone"}"#).unwrap().contains("month for everyone"));
    // a person the policy does not let see everyone is refused by the real port
    let mut plain = iyakki_app_usage::UsageApp::new(Box::new(super::sdk_apps::CoreUsagePort::of(&{
        let mut c = real_cx("t70-usage-plain");
        c.session.policy.manage_settings = false;
        c
    }, "plain")));
    assert!(plain.run_tool("usage_report", r#"{"scope":"everyone"}"#).is_err());
}

// ---- F-SDK-2490: the CALENDAR tools over the real calendar store

#[test]
fn the_calendar_tools_read_a_day_and_switch_an_alarm_in_the_real_calendar_store() {
    use iyakki_app_calendar::port::{CalendarPort, Repeat};
    let cx = real_cx("t70-calendar");
    let mut port = super::calendar_sdk::core_calendar_port(cx.calendar(), cx.audit.clone(), &cx.session.user);
    let now = iyakki_clock::now_unix();
    let day = iyakki_clock::Zone::system();
    let _ = &day;
    port.add_event("Dentist", now + 3600, 45, false, Repeat::None, "bring the form", None).unwrap();
    let alarm = port.add_alarm("Wake up", 6, 30, 0b1111111).unwrap();
    let mut app = iyakki_app_calendar::CalendarApp::new(Box::new(super::calendar_sdk::core_calendar_port(cx.calendar(), cx.audit.clone(), &cx.session.user)));
    let today = app.run_tool("calendar_day", "{}").unwrap();
    assert!(today.contains("Wake up"), "the alarm of the real store is on today's page: {today}");
    assert!(app.run_tool("calendar_day", r#"{"date":"2026-02-30"}"#).is_err());
    assert!(app.run_tool("calendar_view_set", r#"{"page":"clock","alarms":false}"#).unwrap().contains("clock"));
    assert!(app.run_tool("calendar_view_set", r#"{"page":"moon"}"#).is_err());
    assert_eq!(app.run_tool("calendar_alarm_switch", &format!(r#"{{"id":"{}","on":false}}"#, alarm.id)).unwrap(), "The alarm is off.");
    assert!(!port.alarms().iter().find(|a| a.id == alarm.id).unwrap().enabled, "the real store holds the switch");
    assert_eq!(app.run_tool("calendar_alarm_switch", &format!(r#"{{"id":"{}","on":false}}"#, alarm.id)).unwrap(), "The alarm is already off.");
    assert!(app.run_tool("calendar_alarm_switch", r#"{"id":"nope","on":true}"#).is_err());
    assert!(cx.audit.recent(100).iter().any(|l| l.contains("alarm")), "{:?}", cx.audit.recent(100));
}

// ---- F-SDK-982: the SYSTEM, CHECKUP and DEVTOOLS tools over the real machine and the real engines

#[test]
fn the_system_tools_read_the_real_machine_and_refuse_process_one_and_a_run_that_is_not_there() {
    let cx = real_cx("t70-system");
    let mut app = iyakki_app_system::SystemApp::new(Box::new(super::system_sdk::CoreSystemPort::new(&cx)));
    let st = app.run_tool("system_status", "{}").unwrap();
    assert!(st.contains("Processor") && st.contains("Memory"), "{st}");
    assert!(app.run_tool("system_runs", "{}").is_ok());
    assert!(app.run_tool("system_processes", r#"{"sort":"memory"}"#).is_ok());
    let e = app.run_tool("system_stop_process", r#"{"pid":1}"#).unwrap_err();
    assert!(e.contains("system itself") || e.contains("no such process"), "{e}");
    assert!(app.run_tool("system_stop_run", r#"{"id":"no-such-run"}"#).is_err());
    assert!(app.run_tool("system_cluster_log", "{}").is_err());
}

#[test]
fn the_checkup_tools_list_and_skip_steps_through_the_real_checkup_port() {
    let cx = real_cx("t70-checkup");
    let mut app = iyakki_app_checkup::CheckupApp::new(Box::new(super::checkup_sdk::CoreCheckupPort::new(&cx)));
    let st = app.run_tool("checkup_status", "{}").unwrap();
    assert!(st.contains("network") && st.contains("display"), "{st}");
    assert!(app.run_tool("checkup_skip_step", r#"{"step":"camera"}"#).is_ok());
    let after = app.run_tool("checkup_status", "{}").unwrap();
    assert!(after.lines().any(|l| l.to_lowercase().contains("camera") && l.contains("skipped")), "{after}");
    assert!(app.run_tool("checkup_skip_step", r#"{"step":"warp"}"#).unwrap_err().contains("no step named"));
}

#[test]
fn the_devtools_tools_run_the_real_engines_on_a_text_and_copy_the_output() {
    let cx = real_cx("t70-devtools");
    let mut app = iyakki_app_devtools::DevToolsApp::new(Box::new(super::devtools_sdk::CoreDevToolsPort::new(&cx)));
    let list = app.run_tool("devtools_list", "{}").unwrap();
    assert!(list.contains("Base64") && list.contains("JSON"), "{list}");
    let run = app.run_tool("devtools_run", r#"{"tool":"Base64","input":"hello"}"#).unwrap();
    assert!(run.contains("aGVsbG8="), "the real encoder answered: {run}");
    assert!(app.run_tool("devtools_output", "{}").unwrap().contains("aGVsbG8="));
    assert!(app.run_tool("devtools_run", r#"{"tool":"NoSuchTool","input":"x"}"#).is_err());
}

// ---- F-SDK-1183 and F-SDK-2103: the GIT tools over the real git program in a real repository

fn real_git(dir: &std::path::Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git").arg("-C").arg(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null").output().expect("git runs");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[test]
fn the_git_tools_branch_stage_parts_and_amend_in_a_real_repository_and_name_a_clone_that_is_not_there() {
    if !iyakki_shared::wsexec::git_available() {
        eprintln!("git is not on this machine: the real run is skipped");
        return;
    }
    let mut cx = super::tests::cx_with_admin_store("t70-git-tools");
    cx.session.user = "amy".into();
    cx.services.on_login("amy", "rootpass12", true);
    let (root, _) = iyakki_tile_git::GitPort::default_repos_root(&super::git_port::CxPort(&cx));
    let dir = root.join("real");
    std::fs::create_dir_all(&dir).unwrap();
    real_git(&dir, &["init", "-q", "-b", "main"]);
    real_git(&dir, &["config", "user.name", "Test Person"]);
    real_git(&dir, &["config", "user.email", "test@example.org"]);
    real_git(&dir, &["config", "commit.gpgsign", "false"]);
    let lines: Vec<String> = (1..=40).map(|i| format!("line {i}")).collect();
    std::fs::write(dir.join("a.txt"), lines.join("\n") + "\n").unwrap();
    real_git(&dir, &["add", "a.txt"]);
    real_git(&dir, &["commit", "-q", "-m", "First"]);
    let changed: Vec<String> = lines.iter().enumerate().map(|(i, l)| if i == 1 || i == 37 { format!("{l} changed") } else { l.clone() }).collect();
    std::fs::write(dir.join("a.txt"), changed.join("\n") + "\n").unwrap();

    let mut port = super::git_sdk::CoreGitPort::with_runner(&cx, Arc::new(iyakki_shared::wsexec::System));
    let listed = iyakki_ui_sdk::git::GitPort::clones(&mut port).unwrap();
    assert!(listed.iter().any(|c| c.name == "real"), "the real clone is listed: {:?} in {}", listed.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), root.display());
    let mut host = iyakki_ui_sdk::host::Host::new(iyakki_app_git::GitApp::new(Box::new(port)), iyakki_ui_sdk::look::Look::default(), iyakki_ui_sdk::desktop::Arrangement::single(1280, 720), Box::new(iyakki_ui_sdk::desktop::MemDock::knowing(&[])), Box::new(iyakki_ui_sdk::desktop::MemWallpaper::default()));
    let mut beat = 0u64;
    // the list of clones is read on a thread: ask again until the screen has it
    let b = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || host.app.run_tool("git_branches", r#"{"repo":"real"}"#));
    assert!(b.contains("main (current)"), "{b}");
    assert_eq!(host.app.run_tool("git_parts", r#"{"repo":"real","path":"a.txt"}"#).unwrap(), "2 parts: choose them by number (from 1) in git_stage_parts.");
    // a write runs on a thread and the heartbeat takes its answer: beat until the real repository shows the change
    macro_rules! until {
        ($what:expr, $cond:expr) => {
            iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
                beat += 1000;
                host.tick(beat);
                if $cond { Ok(()) } else { Err($what.to_string()) }
            });
            // the change shows on disk a moment before the heartbeat takes the answer of the write: beat until the screen has let go of it
            iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
                beat += 1000;
                host.tick(beat);
                if host.app.waiting_for_read() { Err("still waiting".to_string()) } else { Ok(()) }
            });
        };
    }
    host.app.run_tool("git_stage_parts", r#"{"repo":"real","path":"a.txt","parts":"2"}"#).unwrap();
    until!("a part is staged", !real_git(&dir, &["diff", "--cached"]).is_empty());
    let staged = real_git(&dir, &["diff", "--cached"]);
    assert!(staged.contains("line 38 changed") && !staged.contains("line 2 changed"), "{staged}");
    until!("the write is taken", host.app.run_tool("git_job", "{}").is_ok());
    host.app.run_tool("git_branch_create", r#"{"repo":"real","name":"fix/tools"}"#).unwrap();
    until!("the branch is made and switched to", real_git(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]) == "fix/tools");
    host.app.run_tool("git_branch_switch", r#"{"repo":"real","name":"main"}"#).unwrap();
    until!("switched back", real_git(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]) == "main");
    host.app.run_tool("git_amend", r#"{"repo":"real","message":"First, amended"}"#).unwrap();
    until!("the last commit is replaced", real_git(&dir, &["log", "-1", "--format=%s"]) == "First, amended");
    assert_eq!(real_git(&dir, &["log", "--format=%s"]).lines().count(), 1, "one commit replaced, not added");
    assert!(host.app.run_tool("git_branches", r#"{"repo":"nowhere"}"#).unwrap_err().contains("no repository named nowhere"));
    for want in ["git.stage-hunks", "git.branch-create", "git.branch-switch", "git.amend"] {
        until!(want, cx.audit.recent(100).join(" ").contains(want));
    }
}

// ---- F-SDK-1162: the FLOWS tools over the real flows environment of the person (the real flow store on disk)

#[test]
fn the_flows_tools_make_export_import_list_and_delete_flows_in_the_real_flow_store() {
    use iyakki_ui_sdk::app::UiApp;
    let cx = real_cx("t70-flows");
    let Some(port) = super::flows_sdk::core_flows_port(&cx) else {
        panic!("the test services give a flows environment");
    };
    let mut app = iyakki_app_flows::FlowsApp::new(Box::new(port));
    let made = UiApp::run_tool(&mut app, "flows_new", r#"{"name":"Morning tidy"}"#).unwrap();
    assert!(made.starts_with("Made ") && made.ends_with("It is a draft."), "{made}");
    let id = made.trim_start_matches("Made ").split('.').next().unwrap().to_string();
    let view = UiApp::run_tool(&mut app, "flows_draft_view", &format!(r#"{{"flow":"{id}"}}"#)).unwrap();
    assert!(!view.is_empty(), "the draft is read back from the real store");
    let text = UiApp::run_tool(&mut app, "flows_export", &format!(r#"{{"flow":"{id}"}}"#)).unwrap();
    assert!(text.contains("Morning tidy"), "{text}");
    let imported = UiApp::run_tool(&mut app, "flows_import", &serde_json::json!({ "text": text }).to_string()).unwrap();
    assert!(imported.contains("Made") || imported.contains("Imported") || !imported.is_empty(), "{imported}");
    assert!(UiApp::run_tool(&mut app, "flows_templates", "{}").is_ok());
    assert_eq!(UiApp::run_tool(&mut app, "flows_history", &format!(r#"{{"flow":"{id}"}}"#)).unwrap(), "This flow has no published version yet.");
    assert!(UiApp::run_tool(&mut app, "flows_export", r#"{"flow":"no-such-flow"}"#).is_err());
    assert_eq!(UiApp::run_tool(&mut app, "flows_delete", &format!(r#"{{"flow":"{id}"}}"#)).unwrap(), format!("Deleted {id}."));
    assert!(UiApp::run_tool(&mut app, "flows_export", &format!(r#"{{"flow":"{id}"}}"#)).is_err(), "gone from the real store");
    assert!(UiApp::run_tool(&mut app, "flows_hooks", "{}").is_ok());
}

// ---- F-SDK-1460 and F-SDK-3705 (in part): the HOST FILES port and app over the REAL core and a REAL host folder

#[test]
fn the_host_files_port_and_app_browse_link_copy_and_save_through_the_real_core_inside_a_real_host_folder() {
    use iyakki_shared::hostfiles as hf;
    use iyakki_ui_sdk::hostfiles::{CopyState, HostFilesPort, OnExists};
    let _g = hf::test_guard();
    let mut cx = super::tests::cx_with_admin_store("t70-hostfiles");
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)).with_policies(Arc::new(iyakki_chatrun::apps::StorePolicies(cx.store.clone()))));
    let user = cx.session.user.clone();
    let root = iyakki_testkit::TestRoot::new("t70-hostfiles-home");
    let host = root.dir("host");
    for p in ["Documents", "Music/Album", ".ssh"] {
        std::fs::create_dir_all(host.join(p)).unwrap();
    }
    std::fs::write(host.join("Documents/a.csv"), "id\n1\n").unwrap();
    std::fs::write(host.join(".ssh/id_rsa"), "secret").unwrap();
    for i in 0..3 {
        std::fs::write(host.join(format!("Music/Album/t{i}.mp3")), [1u8; 100]).unwrap();
    }
    let host = std::fs::canonicalize(host).unwrap();
    hf::set_enabled(true);
    hf::set_host_home(Some(host.clone()));
    let s = |p: &std::path::Path| p.display().to_string();
    let mut p = super::hostfiles_sdk::CoreHostFilesPort::over(cx.core.clone(), &user);
    let l = p.listing("").unwrap();
    let names: Vec<&str> = l.dirs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Documents", "Music"], "no hidden folder: {names:?}");
    assert_eq!(p.listing("/etc").unwrap().dir, s(&host), "a folder outside the home gives the home");
    cx.core.host_files().consent(&user).unwrap();
    let m = p.link(&s(&host.join("Music/Album"))).unwrap();
    assert_eq!((m.name.as_str(), m.write), ("Album", false));
    assert!(p.link(&s(&host)).is_err() && p.link("/etc").is_err());
    p.set_write("Album", true).unwrap();
    assert!(p.mounts()[0].write);
    p.unlink("Album").unwrap();
    assert!(p.mounts().is_empty());
    p.copy_start(&[s(&host.join("Documents/a.csv"))], OnExists::Fail, None);
    let done = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.copy_poll() {
        CopyState::Done(r) => Ok(r),
        _ => Err("still copying".to_string()),
    });
    assert_eq!(done.unwrap().files, 1);
    let uploaded = iyakki_agent::scope::home_root_for_writes(&user, iyakki_agent::services::Services::from_handle(&cx.services).dir()).join("Uploads/a.csv");
    assert_eq!(std::fs::read_to_string(uploaded).unwrap(), "id\n1\n", "the real copy is in the person's own folder");
    p.copy_start(&["/etc/passwd".into()], OnExists::Fail, None);
    let refused = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.copy_poll() {
        CopyState::Done(r) => Ok(r),
        _ => Err("still copying".to_string()),
    });
    assert!(refused.unwrap_err().contains("outside"));
    assert!(p.export(&s(&host.join("Documents")), "../x", "x").is_err());
    hf::set_host_home(None);
    hf::set_enabled(false);
}

// ---- F-SDK-5600: the wallpaper-from-a-picture tool over the REAL core's files and a real home folder

#[test]
fn the_wallpaper_picture_tool_reads_a_real_file_of_the_persons_home_through_the_real_core_and_refuses_what_is_not_a_picture() {
    use iyakki_agent::agent::Risk;
    use iyakki_shared::settingstools::SettingsTools;
    let mut cx = super::tests::cx_with_admin_store("t70-wallpaper");
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)).with_policies(Arc::new(iyakki_chatrun::apps::StorePolicies(cx.store.clone()))));
    cx.services.on_login("root", "rootpass12", true);
    let user = cx.session.user.clone();
    let dir = cx.data_dir().to_path_buf();
    let home = iyakki_agent::scope::home_root_for_writes(&user, &dir);
    std::fs::create_dir_all(home.join("Pictures")).unwrap();
    std::fs::write(home.join("Pictures/note.txt"), "not a picture").unwrap();
    std::fs::write(home.join("Pictures/broken.svg"), "<html><body>not a drawing</body></html>").unwrap();
    std::fs::write(home.join("Pictures/sky.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\"><rect width=\"40\" height=\"20\" fill=\"#ff0000\"/></svg>").unwrap();
    let audits: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let a2 = audits.clone();
    let env = iyakki_chatrun::apps::chat_settings::Env { dir: dir.clone(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
    let t = SettingsTools::new(Arc::new(NoTools), true, iyakki_chatrun::apps::chat_themes::entries(&super::chat_port::CxChat(&cx), &env));
    assert_eq!(t.defs().iter().find(|x| x.spec.name == "display_wallpaper_picture_set").unwrap().risk, Risk::Ask, "a card first");
    for (file, want) in [("Pictures/broken.svg", "not a picture"), ("Pictures/note.txt", "not a png, jpg or svg"), ("Pictures/none.png", "could not be read"), ("../etc/passwd", "could not be re")] {
        let e = t.call("display_wallpaper_picture_set", &serde_json::json!({"file": file})).unwrap_err();
        assert!(e.contains(want), "{file}: {e}");
    }
    assert_eq!(iyakki_uikit::wallpaper::load(&dir, &user), iyakki_uikit::wallpaper::Id::Theme, "the refusals saved nothing");
    t.call("display_wallpaper_picture_set", &serde_json::json!({"file": "Pictures/sky.svg"})).unwrap();
    assert_eq!(iyakki_uikit::wallpaper::load(&dir, &user), iyakki_uikit::wallpaper::Id::Picture);
    let kept = std::fs::read(dir.join("themes").join(&user).join("wallpaper.png")).unwrap();
    let bmp = iyakki_web::png::decode(&kept).expect("the kept file is a PNG");
    let mid = ((bmp.height / 2) * bmp.width + bmp.width / 2) as usize * 4;
    assert_eq!(&bmp.rgba[mid..mid + 3], &[255, 0, 0], "the rectangle of the real SVG file is on the kept picture");
    assert!(audits.lock().unwrap().iter().any(|a| a.contains("wallpaper picture svg")), "{:?}", audits.lock().unwrap());
}
