//! The start of the program splits into steps done once per boot and steps done once per process (F-SPLIT-06, first slice). The program of
//! a live restart is process 1 with /proc mounted, so it is not "pid1" in the sense of `main.rs`; it must run the per-process steps and
//! none of the boot steps. This reads `src/main.rs` (no guest needed) and keeps the two groups apart.

const MAIN: &str = include_str!("../src/main.rs");

fn pos(needle: &str) -> usize {
    MAIN.find(needle).unwrap_or_else(|| panic!("main.rs has no `{needle}`"))
}

/// `main.rs` without the body of `serve_image`: the headless service image is process 1 on its own and does its own boot there (F-WEBSVC-15).
fn without_serve_image() -> String {
    let Some(start) = MAIN.find("\nfn serve_image(") else { return MAIN.to_string() };
    let end = MAIN[start + 1..].find("\nfn ").map_or(MAIN.len(), |e| start + 1 + e);
    format!("{}{}", &MAIN[..start], &MAIN[end..])
}

#[test]
fn the_boot_steps_stay_in_the_pid1_block_and_the_per_process_steps_follow_in_a_block_a_live_restart_enters() {
    let boot_block = pos("            if pid1 {\n                // /proc must exist before the command line can be read");
    let process_block = pos("            if pid1 || restarted {");
    assert!(boot_block < process_block, "the boot block comes first");
    // every boot step is between the two markers
    for step in ["mount_pseudo_filesystems()", "early_boot_critical()", "late_boot(plan)", "run_install_console()"] {
        let at = pos(step);
        assert!(at > boot_block && at < process_block, "`{step}` belongs to the boot part (inside `if pid1`)");
        assert_eq!(without_serve_image().matches(step).count(), MAIN[boot_block..process_block].matches(step).count(), "`{step}` is not called anywhere else (the headless image's own boot, `serve_image`, is the one other place: it is process 1 of a machine that has no shell)");
    }
    // the per-process steps come after the marker, so a restarted program does them
    let tail = &MAIN[process_block..];
    for step in ["start_shell_thread();", "mark_boot_good", "iyakki-webtest", "iyakki-live-restart"] {
        assert!(tail.contains(step), "`{step}` is a per-process step: it must be in the block a live restart enters");
    }
    assert!(!MAIN[boot_block..process_block].contains("start_shell_thread();"), "the shell thread is not a boot step");
}

#[test]
fn a_restarted_program_is_only_recognised_when_it_is_process_one_with_proc_mounted_and_has_a_state_file_for_it() {
    let line = MAIN.lines().find(|l| l.contains("let live_start = if !pid1")).expect("the live start lookup");
    assert!(line.contains("std::process::id() == 1") && line.contains("liverestart::begin"), "{line}");
    // `begin` answers only for a state file naming this very process id and the phase `exec` (tested in liverestart.rs)
}

/// A hot push (docs/development/LIVE-RESTART.md, "Hot push") creates the flag file AFTER the program started, by a patch: the thread that carries out
/// requests must not wait for the flag at start, the core must tell the API what it offers, and a program that could not be started must be reported.
#[test]
fn the_request_thread_runs_without_the_flag_and_the_core_offers_the_live_push_to_the_api() {
    let process_block = pos("            if pid1 || restarted {");
    let tail = &MAIN[process_block..];
    let thread = tail.find("iyakki-live-restart").expect("the request thread");
    let before = &tail[..thread];
    let last_if = before.rfind("if iyakki_core::liverestart::enabled(").map(|i| &before[i..]);
    assert!(last_if.is_none(), "the thread must not be inside `if enabled(...)`: the flag may be created later by a patch");
    assert!(tail.contains("patch::live::set_host(Box::new(iyakki_core::livehost::CoreHost))"));
    assert!(tail.contains("livehost::request_failed(&why)"), "a refused exec is reported to the status and drops the copy kept for the next start");
    assert!(tail.contains("discard_real") && tail.contains("commit_real"), "a rollback drops the copy, a healthy start keeps it");
    assert!(tail.contains("PathBuf::from(\"/proc/self/exe\")"), "the running program is /proc/self/exe: its file is replaced by every hot push");
    assert!(tail.contains("uiprocess_live::stop_children") && tail.contains("uiprocess_live::take_restart()"), "the UI program of the old core is stopped; a pushed UI program restarts the supervisor");
}

/// The new program of a live restart puts the signed-in person back and does not start a second copy of a helper (F-SDK-760, F-SDK-761): both steps
/// are in the start path, the first where the vault keys are read, the second before the first round of the helper supervisor.
#[test]
fn the_new_program_hands_the_session_over_and_stops_the_copies_of_helpers_the_old_core_left() {
    let take = pos("iyakki_core::liverestart::take_over(fd)");
    let who = pos("iyakki_agent::livekeys::hand_over_sessions(");
    let release = pos("iyakki_core::liverestart::release(fd)");
    assert!(take < who && who < release, "the session is handed over between reading the keys and letting the descriptor go");
    let helpers = include_str!("../src/helpers.rs");
    let reconcile = helpers.find("livechildren::reconcile_adopt(").expect("the helper supervisor reconciles the children of the old core (stops the stale copies, adopts the exact ones: F-SDK-4902)");
    let first_tick = helpers.find("r.tick(wanted(").expect("the first round");
    assert!(reconcile < first_tick, "copies are stopped before the first round starts the helpers");
}


/// KI-28401: the browser access (port 8443) was read from `iyakki.web` only in the boot block, so a live-restarted program (and a rollback) came
/// back without it. The setting is now resolved for every program that is process 1, boot or restart, with the same helper, and handed on to the
/// next exec through `IYAKKI_WEB` (the request path starts the new program with no arguments).
#[test]
fn the_browser_access_setting_is_resolved_for_a_restarted_program_too() {
    let decl = pos("let mut web_value: Option<String> = args");
    let boot_block = pos("            if pid1 {\n                // /proc must exist before the command line can be read");
    let between = &MAIN[decl..boot_block];
    assert!(between.contains("restarted") && between.contains("boot::web_setting("), "a restarted program reads iyakki.web with the boot helper before the boot block:\n{between}");
    assert!(MAIN[boot_block..].contains("boot::web_setting("), "the boot block uses the same helper");
    let process_block = pos("            if pid1 || restarted {");
    assert!(MAIN[process_block..process_block + 900].contains("IYAKKI_WEB"), "the resolved setting is kept in the environment for the next live restart and a rollback");
}
