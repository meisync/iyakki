//! F-SDK-3200: the worker threads of the crates BELOW the apps. The apps and the shell start every worker with `iyakki_apps::tab::spawn` (see
//! `worker_threads_ratchet`); a crate below them that runs a closure made in an app on a thread of its own would lose the tab of the thread that made it.
//! The audit of 2026-11-30 found one such place, the jobs of the list-and-detail tiles (`iyakki_uikit::tilekit::Job::spawn`), now wrapped by the program;
//! the crates the apps call for the web, the cameras and the page frames take no closure at all. This test keeps both results.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if !(name.ends_with("_tests.rs") || name == "tests.rs") {
                out.push(p);
            }
        }
    }
}

#[test]
fn a_job_of_the_list_tiles_starts_its_thread_through_the_wrapper_the_program_installs() {
    let src = std::fs::read_to_string(root().join("crates/iyakki-uikit/src/tilekit.rs")).unwrap();
    let spawn_at = src.find("pub fn spawn(").expect("Job::spawn exists");
    let body = &src[spawn_at..src[spawn_at..].find("pub fn take").map_or(src.len(), |n| spawn_at + n)];
    assert!(body.contains("JOB_WRAP.get()"), "Job::spawn hands its closure to the installed wrapper before it starts the thread");
    let apps = std::fs::read_to_string(root().join("crates/iyakki-apps/src/lib.rs")).unwrap();
    assert!(apps.contains("set_job_wrap(") && apps.contains("tab::inherit"), "the apps crate installs the wrapper over `tab::inherit`");
}

/// Words that make a function take a closure to run on another thread.
fn takes_a_send_closure(signature: &str) -> bool {
    signature.contains("Send") && (signature.contains("FnOnce(") || signature.contains("FnMut(") || signature.contains("Fn("))
}

#[test]
fn the_web_camera_and_frame_crates_below_the_apps_run_no_closure_of_an_app_on_a_thread_of_their_own() {
    // audited 2026-11-30: no public function of these crates takes a `Send` closure, except `Preloader::new` (the page's allow list and fetch run on its workers),
    // whose workers start through the installed wrapper
    let preload = std::fs::read_to_string(root().join("crates/iyakki-web/src/preload.rs")).unwrap();
    assert!(preload.contains("WORKER_WRAP.get()") && preload.contains("pub fn set_worker_wrap("), "the preload workers start through the installed wrapper");
    let apps = std::fs::read_to_string(root().join("crates/iyakki-apps/src/lib.rs")).unwrap();
    assert!(apps.contains("set_worker_wrap("), "the apps crate installs it");
    for krate in ["iyakki-web", "iyakki-websession", "iyakki-camio", "iyakki-remoteframe"] {
        let mut files = Vec::new();
        rs_files(&root().join("crates").join(krate).join("src"), &mut files);
        for f in files {
            // the preloader is covered by the wrapper above; the broker's clock and random source are plain functions that never start a thread
            if f.ends_with("iyakki-web/src/preload.rs") || f.ends_with("iyakki-websession/src/broker.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap();
            let mut rest = text.as_str();
            while let Some(i) = rest.find("pub fn ") {
                let sig_end = rest[i..].find(['{', ';']).map_or(rest.len(), |n| i + n);
                let sig = &rest[i..sig_end];
                assert!(!takes_a_send_closure(sig), "{}: a public function takes a Send closure: {}; start its thread with the tab handed in (F-SDK-3200)", f.display(), sig.lines().next().unwrap_or(""));
                rest = &rest[sig_end..];
            }
        }
    }
}
