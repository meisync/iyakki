//! Test 70 lane real6 (2026-12-16): SDK apps driven through the REAL ports of the core: the real job engine (real processes and log files), the real dash engine and its
//! files, and the real connection store with the vault and the core's own HTTP client over a loopback socket. Not covered: a model choosing the tools, a card on a real
//! screen, a real git host (the one on the loopback is a stand-in written here), real hardware.
//! To remove: delete this file and its `mod` line.

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

use iyakki_shared::jobs::{Cmd, Spec, State};
use iyakki_ui_sdk::app::UiApp as _;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::AppCx;

fn real_cx(tag: &str) -> AppCx {
    let mut cx = super::conformance_real::cx(tag);
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)));
    cx
}

fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || f().ok_or_else(|| "not there yet".to_string()))
}

// ---- F-SDK-328: the Stop, Log and Dismiss buttons of the jobs list over the real job engine

fn rects_named(l: &DisplayList, name: &str) -> Vec<Rect> {
    let mut v: Vec<Rect> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some(*r) } else { None }).collect();
    v.sort_by(|a, b| a.y.total_cmp(&b.y));
    v
}

fn tap_rect<A: iyakki_ui_sdk::app::UiApp>(h: &mut Host<A>, r: Rect) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_buttons_of_the_jobs_list_stop_show_the_log_of_and_dismiss_real_jobs_of_the_real_engine() {
    let cx = real_cx("r6-jobs");
    let user = cx.session.user.clone();
    let root = iyakki_testkit::TestRoot::new("r6jobs");
    let dir = root.path().to_path_buf();
    let start = |label: &str, line: &str| cx.jobs().start(&user, &Spec { label: label.into(), cmd: Cmd::Shell(line.into()), cwd: dir.clone(), workspace: String::new() }, &|_: &std::path::Path| Ok(())).unwrap().id;
    let first = start("first", "sleep 60");
    let second = start("second", "sleep 60");
    let done = start("done", "echo hello-from-the-real-job");
    cx.jobs().wait(&user, &done, Duration::from_secs(20)).unwrap();
    let state_of = |id: &str| cx.jobs().visible_all(&user).into_iter().find(|j| j.id == id).map(|j| j.state);
    let mut h = Host::new(iyakki_app_runlog::RunLogApp::new(Box::new(super::runlog_sdk::CoreRunLogPort::new(&cx))), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[iyakki_app_runlog::ID])), Box::new(MemWallpaper::default()));
    h.app.open_item("jobs");
    let l = h.record();
    assert_eq!(rects_named(&l, "Stop").len(), 2, "each running row of the real engine has its own Stop");
    assert_eq!(rects_named(&l, "Dismiss").len(), 1, "the finished row has Dismiss");
    assert_eq!(rects_named(&l, "Log").len(), 3, "a Log on each row");

    // Stop on the second running row ends that real process and leaves the other one running
    let stops = rects_named(&l, "Stop");
    tap_rect(&mut h, stops[1]);
    let stopped = h.app.chosen_job().map(str::to_string).expect("the tapped row is the cursor row");
    assert!(stopped == first || stopped == second, "{stopped}");
    let other = if stopped == first { &second } else { &first };
    until(|| (state_of(&stopped) == Some(State::Stopped)).then_some(()));
    assert_eq!(state_of(other), Some(State::Running), "the other job still runs");
    assert!(cx.audit.recent(200).iter().any(|l| l.contains("job.stop")), "the stop is audited");

    // Log on the finished row shows what the real process wrote
    let mut t = 0u64;
    h.tick({ t += 2000; t });
    let logs = rects_named(&h.record(), "Log");
    let mut seen = false;
    for r in logs {
        tap_rect(&mut h, r);
        if h.app.open_log_id() == Some(done.as_str()) {
            assert!(h.app.log_text().contains("hello-from-the-real-job"), "{}", h.app.log_text());
            seen = true;
            break;
        }
    }
    assert!(seen, "one of the Log buttons is the finished job's");
    h.key(iyakki_ui_sdk::event::UiKey::Esc, Default::default());

    // Dismiss on an ended row removes that job from the engine, the running one stays
    h.tick({ t += 2000; t });
    let dismiss = rects_named(&h.record(), "Dismiss");
    assert_eq!(dismiss.len(), 2, "the stopped and the finished row");
    let before = cx.jobs().visible_all(&user).len();
    tap_rect(&mut h, dismiss[0]);
    assert_eq!(cx.jobs().visible_all(&user).len(), before - 1, "one job dismissed in the engine");
    assert_eq!(state_of(other), Some(State::Running));
    for j in cx.jobs().list(&user) {
        let _ = cx.jobs().stop(&user, &j.id, Duration::from_millis(500));
    }
}

// ---- F-SDK-3005: the DASH chat tools that write, over the real engine and its files

#[test]
fn the_dash_tools_make_change_share_and_delete_boards_in_the_real_engine_and_say_what_they_did() {
    let cx = real_cx("r6-dash");
    cx.store.lock().unwrap().create_user(&cx.session, "annie", "anniepass-123", iyakki_sec::policy::Role::User).unwrap();
    let mut a = iyakki_app_dash::DashApp::new(Box::new(super::dash_sdk::CoreDashPort::new(&cx)));
    let made = a.run_tool("dash_new", r#"{"title":"Real board"}"#).unwrap();
    let id = made.split_whitespace().find(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').starts_with("real-board")).map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').to_string()).unwrap_or_else(|| panic!("no board id in: {made}"));
    assert!(a.boards().iter().any(|b| b.title == "Real board"), "the list was read again from the engine");
    let said = a.run_tool("dash_panel_add", &format!(r#"{{"board":"{id}","title":"Swap","kind":"gauge","query":"swap","unit":"percent","min":0,"max":100,"thresholds":"80:amber,95:red"}}"#)).unwrap();
    assert!(said.contains("is added") && said.contains("saved"), "{said}");
    assert!(a.run_tool("dash_board_set", &format!(r#"{{"board":"{id}","title":"Real board 2","refresh_s":30}}"#)).unwrap().contains("saved"));
    assert!(a.run_tool("dash_board_set", &format!(r#"{{"board":"{id}","refresh_s":7}}"#)).unwrap_err().contains("0, 5, 10, 30, 60 or 300"));
    assert!(a.run_tool("dash_var_set", &format!(r#"{{"board":"{id}","name":"host","kind":"choices","options":"a, b"}}"#)).unwrap().contains("$host is set"));
    assert!(a.run_tool("dash_panel_add", &format!(r#"{{"board":"{id}","title":"X","kind":"sparkles","query":"q"}}"#)).unwrap_err().contains("not a kind of panel"));
    // the engine's own files hold what the tools wrote
    let spec = iyakki_ui_sdk::dash::DashPort::spec(&mut super::dash_sdk::CoreDashPort::new(&cx), &id).unwrap();
    assert_eq!(spec.title, "Real board 2");
    assert_eq!(spec.refresh_s, 30);
    assert!(spec.panels.iter().any(|p| p.title == "Swap"), "{:?}", spec.panels.iter().map(|p| &p.title).collect::<Vec<_>>());
    let exported = a.run_tool("dash_export", &format!(r#"{{"board":"{id}"}}"#)).unwrap();
    assert!(exported.contains("Swap"), "{exported}");
    let shared = a.run_tool("dash_share_set", &format!(r#"{{"board":"{id}","accounts":"annie+"}}"#)).unwrap();
    assert!(shared.contains("Shared with annie"), "{shared}");
    assert!(a.run_tool("dash_shares", &format!(r#"{{"board":"{id}"}}"#)).unwrap().contains("annie: may run the panels again"));
    assert!(a.run_tool("dash_share_set", &format!(r#"{{"board":"{id}","accounts":"nobody-here"}}"#)).is_err(), "an account that does not exist is refused by the real account list");
    assert!(a.run_tool("dash_delete", &format!(r#"{{"board":"{id}"}}"#)).unwrap().contains("Deleted"));
    assert!(!a.boards().iter().any(|b| b.id == id));
    assert!(a.run_tool("dash_delete", &format!(r#"{{"board":"{id}"}}"#)).is_err(), "once");
}

// ---- F-SDK-2103: the clone and page addresses of a repository of a connection, over the real connection store, the real vault and the core's real HTTP client

fn loopback_gitea() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = text.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("/").to_string();
                let (status, body) = if path.starts_with("/api/v1/user/repos") {
                    ("200 OK", serde_json::json!([{"full_name": "ops/infra", "description": "Cluster files", "default_branch": "main", "private": true, "updated_at": "2026-11-01T10:00:00Z", "stars_count": 3, "size": 2048, "clone_url": format!("http://127.0.0.1:{port}/ops/infra.git"), "html_url": format!("http://127.0.0.1:{port}/ops/infra")}]).to_string())
                } else {
                    ("404 Not Found", r#"{"message":"not found"}"#.to_string())
                };
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    port
}

fn git_app_over_the_loopback_host(tag: &str) -> (AppCx, iyakki_app_git::GitApp, String, u16) {
    use iyakki_git_model::gitconn::{Connection, Kind};
    let mut cx = super::tests::cx_with_admin_store(tag);
    cx.session.user = "amy".into();
    cx.services.on_login("amy", "rootpass12", true);
    let port = loopback_gitea();
    let p = super::git_sdk::CoreGitPort::with_parts(&cx, Arc::new(iyakki_k8s_model::wsexec::FakeRunner::new(&["git"])), Arc::new(iyakki_agent::gitnet::NetGit::default()));
    let conns = iyakki_tile_git::GitPort::conns(&super::git_port::CxPort(&cx));
    let c = conns.add(Connection { name: "Lab".into(), kind: Kind::Gitea, url: format!("http://127.0.0.1:{port}"), account: "amy".into(), ..Default::default() }, Some("tok_REALVAULTTOKEN1234")).unwrap();
    (cx, iyakki_app_git::GitApp::new(Box::new(p)), c.id, port)
}

#[test]
fn a_repository_of_a_real_connection_is_found_by_a_real_http_listing_and_its_address_is_copied_by_tool() {
    let (cx, mut app, id, _port) = git_app_over_the_loopback_host("r6-git");
    // the first calls may still be waiting for the network: ask again until the repository list has arrived
    let said = until(|| app.run_tool("git_repo_copy_address", &format!(r#"{{"host":"{id}","repo":"ops/infra"}}"#)).ok());
    assert!(said.starts_with("Copied ") && said.ends_with("/ops/infra.git"), "{said}");
    assert_eq!(iyakki_uikit::ui::clipboard::paste().as_deref(), Some(said.trim_start_matches("Copied ")), "the copy slot holds what the tool said");
    let none = app.run_tool("git_repo_copy_address", &format!(r#"{{"host":"{id}","repo":"ops/missing"}}"#)).unwrap_err();
    assert!(none.contains("not among the repositories"), "{none}");
    assert!(app.run_tool("git_repo_copy_address", r#"{"host":"nope","repo":"ops/infra"}"#).is_err(), "a connection that is not in the store is refused");
    assert!(!cx.audit.recent(200).join("\n").contains("tok_REALVAULTTOKEN1234"), "the vault token is in no audit line");
}

/// KI-26400: the address is built from the host NAME only, so the scheme and the port of the connection are lost (`http://127.0.0.1:PORT` gives `https://127.0.0.1/...`).
/// Closed: the clone and page addresses come from the host's own answer (`RepoRow::clone_url`, `web_url`).
#[test]
fn the_copied_addresses_keep_the_scheme_and_the_port_of_the_connection() {
    let (_cx, mut app, id, port) = git_app_over_the_loopback_host("r6-git-port");
    let said = until(|| app.run_tool("git_repo_copy_address", &format!(r#"{{"host":"{id}","repo":"ops/infra"}}"#)).ok());
    assert_eq!(said, format!("Copied http://127.0.0.1:{port}/ops/infra.git"));
    let web = app.run_tool("git_repo_copy_address", &format!(r#"{{"host":"{id}","repo":"ops/infra","web":true}}"#)).unwrap();
    assert_eq!(web, format!("Copied http://127.0.0.1:{port}/ops/infra"));
}

// ---- F-SDK-326: select and copy text of a run record read from the real run store

#[test]
fn a_record_saved_in_the_real_run_store_is_selected_whole_and_copied_with_the_keys() {
    use iyakki_shared::agent::RunEvent;
    use iyakki_shared::runs::RunLog as CoreLog;
    use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
    let cx = real_cx("r6-record");
    let user = cx.session.user.clone();
    let log = CoreLog { id: "0123456789ab".into(), session: None, task_id: None, row: None, agent: None, origin: None, user: user.clone(), started: iyakki_clock::now_unix() as u64, prompt: "Tidy the notes folder".into(), status: "completed".into(), events: vec![RunEvent::Final { text: "I left the files alone.".into() }] };
    cx.runs().save(&log).unwrap();
    let mut h = Host::new(iyakki_app_runlog::RunLogApp::new(Box::new(super::runlog_sdk::CoreRunLogPort::new(&cx))), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[iyakki_app_runlog::ID])), Box::new(MemWallpaper::default()));
    h.tick(100);
    h.record();
    h.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL));
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    let all = iyakki_uikit::ui::clipboard::paste().expect("Ctrl+C put the selection in the copy slot");
    assert!(all.contains("Tidy the notes folder") && all.contains("I left the files alone."), "{all}");
}
