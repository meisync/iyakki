//! A browser tab drawn by the program over the REAL core's UI socket (F-SDK-1421, F-SDK-1420): the core's broker queues the open command with a
//! core-minted token, the program's web worker takes it over the socket, redeems the token, builds a real shell for the account on a connection of
//! its own, draws it into the per-session file and answers keys, the clipboard and the display-list request. No QEMU, no browser: the core's side is
//! the broker, the program's side is the real worker. Linux only.
#![cfg(all(target_os = "linux", feature = "socket-shell"))]

mod common;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Device;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_ui_bin::socket_shell::environment;
use iyakki_websession::frame::FrameReader;
use iyakki_websession::{AppReply, AppReq, Broker, Op, RawInput, Report};



/// A stop flag of this test alone (leaked, so it lives as long as the worker needs it; no state shared between tests).
fn stop_flag() -> &'static AtomicBool {
    Box::leak(Box::new(AtomicBool::new(false)))
}

/// Reports of the session until `pred` finds one, at most `secs` seconds; everything seen is returned with the index of the match.
fn wait_for(b: &Broker, session: &str, who: &str, secs: u64, pred: impl Fn(&Report) -> bool) -> Option<Vec<Report>> {
    let end = Instant::now() + Duration::from_secs(secs);
    let mut all = Vec::new();
    while Instant::now() < end {
        match b.take(session, who, Duration::from_millis(100)) {
            Ok(v) => {
                let hit = v.iter().any(&pred);
                all.extend(v);
                if hit {
                    return Some(all);
                }
            }
            Err(e) => panic!("the session ended while waiting: {e}; seen {all:?}"),
        }
    }
    None
}

#[test]
fn a_real_shell_is_drawn_for_a_browser_tab_by_the_program_and_answers_keys_and_requests() {
    let dev = Device::new("websession");
    let dir = std::path::PathBuf::from("/tmp").join(format!("iyk-wsreal-{}", std::process::id()));
    // the folder is NOT made here: the core's broker makes it when it opens the first window (KI-3945: nothing made /run/iyakki/web on the image)
    let _ = std::fs::remove_dir_all(&dir);
    let broker = Arc::new(Broker::new(dir.clone()));
    let core = iyakki_agent::contract_local::core_for(&dev.svc);
    let roots = dev.roots().with_web_sessions(broker.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &dev.dir.join("web.sock"), &facets).unwrap();
    // the program's first start installs the process-wide handles; then its web worker serves the core's sessions
    let _env = environment(on.path(), false, 3, &std::thread::yield_now).unwrap();
    iyakki_ui_bin::websessions::spawn(on.path().to_path_buf(), stop_flag()).unwrap();
    // the core waits for the program to ask for work, then opens a window for root (who typed the password)
    let ready = Instant::now() + Duration::from_secs(10);
    while !broker.ui_running() && Instant::now() < ready {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(broker.ui_running(), "the program asks the core for work");
    let session = broker.open("root", Some("rootpass12".into()), 800, 600).unwrap();
    broker.send(&session, "root", Op::Viewing(true)).unwrap();
    // the first picture: a whole picture of the size asked, in the file the core named, not one flat colour
    let seen = wait_for(&broker, &session, "root", 60, |r| matches!(r, Report::Frame(_))).expect("the program draws the first picture");
    let Report::Frame(f) = seen.iter().find(|r| matches!(r, Report::Frame(_))).unwrap() else { unreachable!() };
    let (w, h, _) = f.parts().unwrap();
    assert_eq!((w, h), (800, 600));
    let reader = FrameReader::open(&dir, &session).unwrap();
    let (head, pixels) = reader.read_all().unwrap();
    assert_eq!((head.w, head.h), (800, 600));
    let colours: std::collections::HashSet<[u8; 4]> = pixels.chunks_exact(4).step_by(37).map(|p| [p[0], p[1], p[2], p[3]]).collect();
    assert!(colours.len() > 4, "a real desktop has more than a few colours, saw {}", colours.len());
    // the token was redeemed (the worker would not draw otherwise) and cannot be used again: the broker shows the session open
    assert_eq!(broker.list(), vec![("root".to_string(), Broker::short(&session).to_string(), "open")]);
    // a key reaches the real shell and changes the picture
    let before = head.seq;
    for key in ["F1", "Enter"] {
        broker.send(&session, "root", Op::Input(RawInput::Key { key: key.into(), code: None, ctrl: false, alt: false, shift: false })).unwrap();
    }
    broker.send(&session, "root", Op::Full).unwrap();
    wait_for(&broker, &session, "root", 30, |r| matches!(r, Report::Frame(_))).expect("a new picture after the keys");
    assert!(reader.head().unwrap().seq > before, "the program drew again");
    // a display-list request is answered by this tab's shell
    broker.send(&session, "root", Op::App { id: 7, req: AppReq::Open { app: "sample".into(), w: 800, h: 600 } }).unwrap();
    let seen = wait_for(&broker, &session, "root", 30, |r| matches!(r, Report::Reply { id: 7, .. })).expect("an answer to the request");
    let reply = seen.into_iter().find_map(|r| match r {
        Report::Reply { id: 7, reply } => Some(reply),
        _ => None,
    });
    match reply.expect("reply") {
        AppReply::Text(t) => assert!(t.starts_with("iyakki-display-list"), "{}", &t[..t.len().min(40)]),
        other => panic!("{other:?}"),
    }
    // the file transfer asks the core's files facet; this harness core serves none, and the refusal is carried to the page in the core's own words,
    // never turned into a success or a silence
    broker.send(&session, "root", Op::App { id: 8, req: AppReq::Save { path: "from-tab.txt".into(), hex: iyakki_websession::wire::hex(b"hello") } }).unwrap();
    let seen = wait_for(&broker, &session, "root", 30, |r| matches!(r, Report::Reply { id: 8, .. })).expect("an answer to the save");
    assert!(seen.iter().any(|r| matches!(r, Report::Reply { id: 8, reply: AppReply::Refused { message, .. } } if message.contains("no file browser"))), "{seen:?}");
    // closing ends the tab's shell and removes its picture file
    broker.close(&session, "root");
    let gone = Instant::now() + Duration::from_secs(10);
    while dir.join(format!("{session}.fb")).exists() && Instant::now() < gone {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!dir.join(format!("{session}.fb")).exists(), "the picture file went with the session");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_session_for_an_account_the_core_does_not_know_ends_with_a_reason_and_draws_nothing() {
    let dev = Device::new("websession-unknown");
    let dir = std::path::PathBuf::from("/tmp").join(format!("iyk-wsreal2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let broker = Arc::new(Broker::new(dir.clone()));
    let core = iyakki_agent::contract_local::core_for(&dev.svc);
    let roots = dev.roots().with_web_sessions(broker.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &dev.dir.join("web2.sock"), &facets).unwrap();
    let _env = environment(on.path(), false, 3, &std::thread::yield_now).unwrap();
    iyakki_ui_bin::websessions::spawn(on.path().to_path_buf(), stop_flag()).unwrap();
    let ready = Instant::now() + Duration::from_secs(10);
    while !broker.ui_running() && Instant::now() < ready {
        std::thread::sleep(Duration::from_millis(50));
    }
    // the core minted a token for a name that is no account (a bug of a caller, never a sign-in): the program says why it draws nothing
    let session = broker.open("nobody", None, 800, 600).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    let mut why = None;
    while Instant::now() < end && why.is_none() {
        if let Err(iyakki_websession::SendError::Closed(w)) = broker.take(&session, "nobody", Duration::from_millis(100)) {
            why = Some(w);
        }
    }
    let why = why.expect("the session ends");
    assert!(why.contains("not known"), "{why}");
    assert!(!dir.join(format!("{session}.fb")).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two browser tabs of two different accounts at once (F-SDK-1443): each tab's apps ask the core over the tab's OWN connection, so each gets its own
/// answers; the program's first connection (nobody signed in on it) and a tab of the other account are refused by the core, also on the raw wire.
#[test]
fn two_tabs_of_two_accounts_ask_the_core_over_their_own_connections_with_no_cross_talk() {
    use iyakki_agent_api::ServicesHandle as _;
    let dev = Device::new("tabs-two");
    {
        let mut users = dev.users.lock().unwrap();
        let root = users.authenticate("root", "rootpass12").unwrap();
        users.create_user(&root, "gus", "gusgus123456", iyakki_sec::policy::Role::User).unwrap();
    }
    let core = iyakki_agent::contract_local::core_for(&dev.svc);
    let roots = dev.roots();
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &dev.dir.join("tabs.sock"), &facets).unwrap();
    // the program's first connection: nobody signs in on it
    let _main = environment(on.path(), false, 3, &std::thread::yield_now).unwrap();
    let root_tab = iyakki_ui_bin::socket_shell::session_tab(on.path(), "root").ok().expect("root's tab");
    let gus_tab = iyakki_ui_bin::socket_shell::session_tab(on.path(), "gus").ok().expect("gus's tab");
    for (tab, name, pw, admin) in [(&root_tab, "root", "rootpass12", true), (&gus_tab, "gus", "gusgus123456", false)] {
        let report = tab.handles.services.as_ref().unwrap().on_login(name, pw, admin);
        assert!(!format!("{report:?}").is_empty());
    }
    let policy = iyakki_sec::policy::Role::User.template();
    let probe = dev.dir.join("svc").join("probe.txt");
    // what the core says when the connection's person is not the one named: its own words about the binding
    let bound = |e: &str| e.contains("signed in on this connection") || e.contains("may not act as");
    // outside any tab the apps' handles are the first connection's: nobody is signed in there, so the core refuses by the binding
    let outside = iyakki_apps::file_scope().check_read(&policy, "gus", &probe).unwrap_err();
    assert!(outside.contains("nobody is signed in"), "{outside}");
    // both tabs at once, each thread in its own tab, many times: only its own account is ever answered
    let (rh, gh) = (root_tab.handles, gus_tab.handles);
    let (p1, p2, f1, f2) = (policy.clone(), policy.clone(), probe.clone(), probe.clone());
    let t1 = std::thread::spawn(move || {
        let _in = iyakki_apps::tab::enter_tab(rh);
        for _ in 0..20 {
            let own = iyakki_apps::file_scope().check_read(&p1, "root", &f1);
            assert!(own.as_ref().err().is_none_or(|e| !e.contains("signed in on this connection") && !e.contains("may not act as")), "root's tab is answered for root: {own:?}");
            let other = iyakki_apps::file_scope().check_read(&p1, "gus", &f1).unwrap_err();
            assert!(other.contains("may not act as gus"), "root's tab is refused for gus: {other}");
        }
    });
    let t2 = std::thread::spawn(move || {
        let _in = iyakki_apps::tab::enter_tab(gh);
        for _ in 0..20 {
            let own = iyakki_apps::file_scope().check_read(&p2, "gus", &f2);
            assert!(own.as_ref().err().is_none_or(|e| !e.contains("signed in on this connection") && !e.contains("may not act as")), "gus's tab is answered for gus: {own:?}");
            let other = iyakki_apps::file_scope().check_read(&p2, "root", &f2).unwrap_err();
            assert!(other.contains("may not act as root"), "gus's tab is refused for root: {other}");
        }
    });
    t1.join().unwrap();
    t2.join().unwrap();
    // a hostile program sending the call straight on gus's connection
    let e = gus_tab.rpc.call::<serde_json::Value>("ServicesHandle", 0, "scope_check_read", serde_json::json!([policy, "root", probe])).unwrap_err();
    assert!(bound(&e) && e.contains("may not act as root"), "{e}");
    // the tab ends: its socket is closed, the handles that stay answer nothing
    gus_tab.rpc.close();
    assert!(gus_tab.rpc.call::<serde_json::Value>("ServicesHandle", 0, "scope_check_read", serde_json::json!([policy, "gus", probe])).is_err());
    root_tab.rpc.close();
    drop(on);
}
