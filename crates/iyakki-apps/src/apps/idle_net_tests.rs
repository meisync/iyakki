//! KI-34700 (KI-34400, KI-32201): which native apps may sit on the slow safety redraw while nothing moves, and which keep the shell's 100 ms net.
//! The shell draws an idle app every `idle_redraw_ms` (trait default 100 ms; one 4K frame is ~60 ms, so the default costs ~5 frames a second of
//! nothing). A screen may ask for the slow net only when nothing in it depends on time or on a result that arrives without an event: no caret blink
//! (a focused text field), no "..." dots, no polling on `Event::Tick` that has no `wants_redraw`, no clock, no media, camera, terminal or job.

use super::unserved::UnservedApp;
use super::usage::UsageApp;
use super::{App, AppCx};
use crate::gfx::Icon;

/// The slow net the quiet screens ask for (ms), the same as Doctor and the quiet SDK apps.
const SLOW: u64 = 5000;

fn cx() -> AppCx {
    super::tests::cx_with_admin_store("idle-net-table")
}

/// Quiet screens: the net is slow (and an event, a key or `wants_redraw` still draws at once).
#[test]
fn quiet_native_apps_sit_on_the_slow_net() {
    let cx = cx();
    let table: Vec<(&str, Box<dyn App>)> = vec![
        ("unserved: a fixed message", Box::new(UnservedApp::new("FLOWS", Icon::Flows, [200, 120, 40, 255], "not served"))),
        ("usage: charts of a fixed log, no text field, no tick", Box::new(UsageApp::new(&cx))),
    ];
    for (what, app) in &table {
        assert!(app.idle_redraw_ms() >= SLOW, "{what}: idle net {} ms, wanted >= {SLOW}", app.idle_redraw_ms());
    }
}

/// Every file that implements `App` either answers `idle_redraw_ms` itself or is on this list with the reason it keeps the 100 ms default. A new app
/// that is on neither fails here: whoever adds it decides, with the rules above.
const KEEPS_DEFAULT: &[(&str, &str)] = &[
    ("auth/mod.rs", "sign-in: caret blink and the clock second"),
    ("browser.rs", "page frames, caret"),
    ("calendar.rs", "event form caret blink"),
    ("camera.rs", "live camera"),
    ("cameras.rs", "live camera list, connecting dots, recording"),
    ("chat.rs", "streaming answers, caret"),
    ("checkup.rs", "blinking status and the running check"),
    ("cli.rs", "terminal output, caret"),
    ("dash.rs", "live charts, embedded chat"),
    ("data.rs", "editing, polling"),
    ("devtools/mod.rs", "its input field is focused: caret blink"),
    ("disks_tile.rs", "job dots, secret fields with caret"),
    ("edit.rs", "editor caret"),
    ("flows.rs", "running flows polled on ticks"),
    ("git_tile.rs", "filter field caret"),
    ("ide.rs", "editor, terminal, jobs"),
    ("inbox.rs", "async messages without wants_redraw"),
    ("k8s_tile.rs", "cluster polled on ticks"),
    ("lab.rs", "path fields with caret, running jobs"),
    ("linuxwin.rs", "a window of live frames, polled on ticks"),
    ("markdown.rs", "polls waiting results on ticks without wants_redraw"),
    ("mcp.rs", "servers polled, fields with caret"),
    ("media.rs", "playback, download progress"),
    ("mesh.rs", "scan dots, form caret"),
    ("pdfview.rs", "pages rendered later on ticks, password field caret"),
    ("rag.rs", "query caret, working dots"),
    ("remotefiles.rs", "transfer dots, polling every few ticks"),
    ("sample.rs", "the SDK sample plays animations"),
    ("scan.rs", "scan dots, form caret"),
    ("settings.rs", "many tabs with fields, bluetooth scan, test sounds"),
    ("skills.rs", "fields with caret"),
    ("system.rs", "process list refreshed every second on ticks"),
    ("tile.rs", "tile host: ticks for its tiles"),
    ("tile_remote.rs", "remote frames pushed by tick"),
    ("tile_wasm.rs", "a guest tile asks for its own frames"),
    ("users.rs", "form caret blink"),
];

fn impl_files(dir: &std::path::Path, rel: &str, out: &mut Vec<(String, String)>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = format!("{rel}{}", p.file_name().unwrap().to_string_lossy());
        if p.is_dir() {
            impl_files(&p, &format!("{name}/"), out);
        } else if name.ends_with(".rs") && !name.contains("test") {
            let src = std::fs::read_to_string(&p).unwrap();
            // only the code before the file's own `mod tests`
            let code = src.split("#[cfg(test)]\nmod ").next().unwrap_or("").to_string();
            if code.contains("impl App for ") {
                out.push((name, code));
            }
        }
    }
}

#[test]
fn every_app_either_chooses_its_net_or_is_listed_with_the_reason_it_keeps_the_default() {
    let mut files = Vec::new();
    impl_files(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/apps")), "", &mut files);
    assert!(files.len() > 30, "found the app files: {}", files.len());
    let mut unlisted = Vec::new();
    for (name, code) in &files {
        let chooses = code.contains("fn idle_redraw_ms");
        let listed = KEEPS_DEFAULT.iter().any(|(f, _)| f == name);
        if !chooses && !listed {
            unlisted.push(name.clone());
        }
        assert!(!(chooses && listed), "{name} chooses its net and is also on the keeps-default list: take it off the list");
    }
    assert!(unlisted.is_empty(), "apps that neither choose their idle net nor say why they keep 100 ms: {unlisted:?}");
    for (f, why) in KEEPS_DEFAULT {
        assert!(files.iter().any(|(n, _)| n == f), "{f} ({why}) is listed but is not an app file any more");
    }
}
