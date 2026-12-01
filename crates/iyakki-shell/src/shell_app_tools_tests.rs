//! The chat tools of the open SDK apps reach the core (F-SDK-2480, D-APPTOOLS-01): the shell tells the core what the open apps offer, runs the call the
//! assistant made in the app, answers it, and offers nothing while the screen is locked or the app is closed. The core here is the fake one with the real broker.

use super::tests::*;
use super::*;
use iyakki_core_api::apptools::{OfferedTools as _, ToolCall};
use iyakki_core_fake::FakeCore;

fn rig(tag: &str) -> (Shell, Arc<FakeCore>) {
    let (mut sh, _) = shell_with_users(tag);
    let core = Arc::new(FakeCore::new());
    sh.set_core_for_test(core.clone());
    login(&mut sh, "root", "rootpass12");
    (sh, core)
}

fn tick(sh: &mut Shell, n: usize) {
    for _ in 0..n {
        sh.handle(&Event::Tick);
    }
}

fn open_pdf(sh: &mut Shell) {
    sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, "pdf").unwrap();
    sh.open_for_test(PApp::Pdf);
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
}

fn names(core: &FakeCore) -> Vec<String> {
    core.app_tools_fake().listed("root").into_iter().map(|t| t.name).collect()
}

#[test]
fn the_tools_of_the_open_sdk_app_reach_the_core_with_the_apps_prefix_and_a_call_runs_in_the_app() {
    let (mut sh, core) = rig("apptools-open");
    assert!(names(&core).is_empty(), "nothing is open");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    let n = names(&core);
    assert!(n.contains(&"pdf__pdf_view_status".to_string()) && n.contains(&"pdf__pdf_view_open".to_string()), "{n:?}");
    let listed = core.app_tools_fake().listed("root");
    assert!(listed.iter().find(|t| t.name == "pdf__pdf_view_open").unwrap().ask, "an asking tool stays asking");
    assert!(!listed.iter().find(|t| t.name == "pdf__pdf_view_status").unwrap().ask);
    // the assistant calls a tool: the call waits at the core, the shell takes it on a heartbeat, runs it in the app and answers
    let c = core.clone();
    let call = std::thread::spawn(move || c.app_tools_fake().call("root", "pdf__pdf_view_status", "{}"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !call.is_finished() {
        tick(&mut sh, 3);
        assert!(std::time::Instant::now() < deadline, "the call was never answered");
        std::thread::yield_now();
    }
    assert_eq!(call.join().unwrap().unwrap(), "No PDF is open in the reader.");
}

#[test]
fn an_app_that_refuses_gives_the_assistant_its_sentence() {
    let (mut sh, core) = rig("apptools-refuse");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    let c = core.clone();
    let call = std::thread::spawn(move || c.app_tools_fake().call("root", "pdf__pdf_view_goto", r#"{"page":3}"#));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !call.is_finished() {
        tick(&mut sh, 3);
        assert!(std::time::Instant::now() < deadline, "the call was never answered");
        std::thread::yield_now();
    }
    let e = call.join().unwrap().unwrap_err();
    assert!(!e.is_empty() && !e.contains("not offered"), "the app answered, in words: {e}");
}

#[test]
fn closing_the_app_takes_its_tools_away_at_once() {
    let (mut sh, core) = rig("apptools-close");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    assert!(!names(&core).is_empty());
    sh.screen = Screen::Launcher;
    sh.stash = None;
    tick(&mut sh, 45);
    assert!(names(&core).is_empty(), "no app is open: {:?}", names(&core));
    let e = core.app_tools_fake().call("root", "pdf__pdf_view_status", "{}").unwrap_err();
    assert!(e.contains("not offered"), "{e}");
}

#[test]
fn a_locked_screen_offers_nothing_and_a_call_that_reaches_the_shell_anyway_is_refused_in_words() {
    let (mut sh, core) = rig("apptools-lock");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    assert!(!names(&core).is_empty());
    assert!(sh.lock_screen("test"));
    tick(&mut sh, 45);
    assert!(names(&core).is_empty(), "the screen is locked");
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "pdf".into(), tool: "pdf_view_status".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("locked"), "{e}");
}

#[test]
fn a_call_for_an_app_that_is_not_open_is_refused_by_name_and_the_open_apps_are_not_asked() {
    let (mut sh, _core) = rig("apptools-unknown");
    open_pdf(&mut sh);
    tick(&mut sh, 3);
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "voice".into(), tool: "pdf_view_status".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("voice") && e.contains("not open"), "{e}");
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "pdf".into(), tool: "no_such_tool".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("not open"), "a tool the app does not list is not run: {e}");
}
