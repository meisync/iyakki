//! What a program that hosts the SDK apps gives the SDK at start so the thread that draws never waits (owner 2026-12-20): what a worker thread of
//! `iyakki_ui_sdk::jobs` runs first (the UI program marks it as a background thread of its connection to the core), and how the program reads its
//! own memory (the SDK reads nothing of the machine; the slow-heartbeat line of `iyakki_ui_sdk::host` then says the memory and each app's share of
//! its growth). Both are set once; a second call changes nothing. HOW TO REMOVE: this file, its `mod` line and the call in the UI program.

/// Install both. `worker_start` runs once on every worker thread of the SDK's job pools; `memory_kb` answers the program's resident memory in kB.
pub fn install(worker_start: fn(), memory_kb: fn() -> u64) {
    let _ = WORKER_START.set(worker_start);
    iyakki_ui_sdk::jobs::set_worker_start(worker_start);
    iyakki_ui_sdk::host::set_memory_probe(memory_kb);
}

static WORKER_START: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// What a worker thread of an app runs first (`tab::spawn`, `tab::spawn_named`): the installed mark, so the Store's, the PDF's, the browser's and
/// every other app thread's calls to the core are started as jobs and never hold the connection the draw thread needs (KI-50301). Nothing when
/// no program installed one (the in-process program, a test).
pub fn worker_started() {
    if let Some(f) = WORKER_START.get() {
        f();
    }
}

/// The resident memory in kB out of the text of the kernel's `statm` line of a process (`size resident shared ...`, in pages); 0 when it cannot be read.
pub fn resident_kb(statm: &str, page_kb: u64) -> u64 {
    statm.split_whitespace().nth(1).and_then(|p| p.parse::<u64>().ok()).map_or(0, |pages| pages * page_kb)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static STARTED: AtomicUsize = AtomicUsize::new(0); // flaky-ok: only the one test in this module installs the mark and reads this count
    thread_local! {
        static MARKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; // flaky-ok: per thread, nothing shared between tests
    }
    fn mark() {
        MARKED.with(|m| m.set(true));
        STARTED.fetch_add(1, Ordering::SeqCst);
    }
    fn no_memory() -> u64 {
        0
    }

    #[test]
    fn every_worker_thread_of_an_app_runs_the_installed_mark_first() {
        super::install(mark, no_memory);
        assert!(!MARKED.with(|m| m.get()), "the thread that installs is not marked");
        let seen = crate::tab::spawn(|| MARKED.with(|m| m.get())).join().unwrap();
        assert!(seen, "a thread started with tab::spawn is marked before its work runs");
        let named = crate::tab::spawn_named("nowait-test", None, || MARKED.with(|m| m.get())).unwrap().join().unwrap();
        assert!(named, "and one started with tab::spawn_named");
        assert!(STARTED.load(Ordering::SeqCst) >= 2);
        assert!(!MARKED.with(|m| m.get()));
    }

    #[test]
    fn the_resident_memory_is_the_second_number_in_pages() {
        assert_eq!(super::resident_kb("105432 25600 3100 12 0 60000 0\n", 4), 102_400);
        assert_eq!(super::resident_kb("", 4), 0);
        assert_eq!(super::resident_kb("12 x", 4), 0);
    }
}
