//! F-SDK-331 and F-SDK-9303 (lane C3, 2026-12-02): the Jobs strip of the Chat app, an embedded `JobsView` over the SDK's run-log port. Written before the
//! strip (red first). The core-backed port is the RUNS app's `CoreRunLogPort` (iyakki-apps). HOW TO REMOVE: delete this file, `mod jobs;`, `ChatApp::with_jobs`,
//! the chip `Jobs`, the two tools and the strip in `view`.

use super::*;
use iyakki_ui_sdk::runlog::MemRunLog;

fn with_jobs(m: &MemRunLog) -> Host<ChatApp> {
    let d = MemChatDesk::new();
    Host::new(ChatApp::new(Box::new(d)).with_jobs(Box::new(m.clone())), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn call(h: &mut Host<ChatApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(&ToolInvocation { call: "1".into(), tool: tool.into(), args: args.into() })
}

#[test]
fn the_jobs_chip_is_there_only_when_the_host_gave_a_port_and_the_port_is_not_asked_while_the_strip_is_hidden() {
    let (mut plain, _d) = host();
    assert!(!plain.record().a11y().iter().any(|n| n.name.starts_with("Jobs")));
    let m = MemRunLog::demo();
    let mut h = with_jobs(&m);
    assert!(h.record().a11y().iter().any(|n| n.name.starts_with("Jobs")));
    for _ in 0..5 {
        tick(&mut h);
    }
    assert!(m.calls().iter().all(|(c, _)| c != "jobs"), "hidden: the core is not asked: {:?}", m.calls());
}

#[test]
fn the_strip_lists_the_jobs_opens_a_log_and_escape_closes_the_log_then_the_strip() {
    let m = MemRunLog::demo();
    let mut h = with_jobs(&m);
    h.record();
    tap(&mut h, "Jobs: hidden");
    tick(&mut h);
    assert!(shows(&mut h, "Build the docs"), "{:?}", h.record().texts());
    tap(&mut h, "Log");
    assert!(h.app.jobs_open_log().is_some());
    key(&mut h, UiKey::Esc);
    assert!(h.app.jobs_open_log().is_none() && h.app.jobs_shown(), "the first Esc closes the log only");
    assert!(matches!(key(&mut h, UiKey::Esc), Flow::Stay), "the second Esc closes the strip and does not leave the chat");
    assert!(!h.app.jobs_shown());
    assert!(!shows(&mut h, "Build the docs"));
}

#[test]
fn stop_on_the_strip_asks_the_port_once() {
    let m = MemRunLog::demo();
    let mut h = with_jobs(&m);
    h.record();
    tap(&mut h, "Jobs: hidden");
    tick(&mut h);
    tap(&mut h, "Stop");
    assert_eq!(m.stops(), vec!["j1".to_string()]);
}

#[test]
fn the_chat_tools_list_the_jobs_for_free_and_stopping_one_asks() {
    let specs = tool_specs();
    assert_eq!(specs.iter().find(|t| t.name == "chat_jobs").map(|t| t.ask), Some(false));
    assert_eq!(specs.iter().find(|t| t.name == "chat_job_stop").map(|t| t.ask), Some(true));
    let m = MemRunLog::demo();
    let mut h = with_jobs(&m);
    let said = call(&mut h, "chat_jobs", "{}").unwrap();
    assert!(said.contains("j1") && said.contains("Build the docs") && said.contains("running"), "{said}");
    assert!(call(&mut h, "chat_job_stop", r#"{"id":"j1"}"#).unwrap().contains("Stopping"));
    assert_eq!(m.stops(), vec!["j1".to_string()]);
    assert!(call(&mut h, "chat_job_stop", r#"{"id":"nope"}"#).unwrap_err().contains("no job"));
    // a window without the port says so in a sentence
    let (mut plain, _d) = host();
    assert!(call(&mut plain, "chat_jobs", "{}").unwrap_err().contains("no jobs list"));
}

#[test]
fn the_strip_stays_inside_the_pane_at_three_sizes() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let m = MemRunLog::demo();
        let d = MemChatDesk::new();
        let mut h = Host::new(ChatApp::new(Box::new(d)).with_jobs(Box::new(m)), Look::default(), Arrangement::single(w, hh), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        h.record();
        tap(&mut h, "Jobs: hidden");
        tick(&mut h);
        let l = h.record();
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= hh as f32 + 0.5, "{} leaves the pane at {w}x{hh}: {r:?}", hit.name);
            }
        }
    }
}
