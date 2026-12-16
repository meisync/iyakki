//! No test hangs (docs/development/TEST-FRAMEWORK.md, rule 1). The body of a test runs in its own named thread; the caller waits for it
//! with a budget. When the budget ends the watchdog writes what every thread of the test was waiting for (the kit waits and their names,
//! the kit locks held, the threads still running, the last events), ends the kit waits of the test so its threads unwind, and returns the
//! report as the failure. A stuck test costs its budget, never the gate's.

use crate::reg;
use std::sync::mpsc;
use std::time::Duration;

/// The words of a panic.
pub fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic without words".to_string())
}

/// Runs `body` in a thread named after the test, for at most `budget`. `Ok(value)` when it ended; `Err(words)` with the panic's own words
/// when it panicked, or with the watchdog report when the budget ended.
pub fn guarded<T: Send + 'static>(name: &str, budget: Duration, body: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    guarded_as(reg::new_test_id(), name, budget, body)
}

pub(crate) fn guarded_as<T: Send + 'static>(test: u64, name: &str, budget: Duration, body: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name(format!("kit:{}", name.chars().take(40).collect::<String>())).spawn(move || {
        reg::set_current_test(test);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).map_err(panic_text);
        let _ = tx.send(r);
    });
    if let Err(e) = spawned {
        return Err(format!("testkit: the thread of {name} could not be started: {e}"));
    }
    match rx.recv_timeout(budget) {
        Ok(r) => r,
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(format!("testkit: the thread of {name} ended without a result")),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            // the report first (it shows the waits as they are), then the waits are ended so the threads unwind
            let report = reg::report(test);
            reg::cancel(test);
            let unwound = rx.recv_timeout(Duration::from_secs(2)).is_ok();
            Err(format!(
                "testkit watchdog: {name} did not end within its budget of {budget:?} and was stopped (a hang or a deadlock, not a slow machine: budgets are far above what a loaded machine needs)\n{report}\n{}",
                if unwound { "the test thread unwound after its wait was ended" } else { "the test thread is still stuck in code the kit cannot end; it is left behind and ends with the test program" }
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_of_a_stuck_test_lists_the_lock_it_holds_the_wait_it_is_in_and_its_last_event() {
        use crate::sync::{OrderedMutex, Watch};
        let report = guarded("held-lock-selftest", Duration::from_millis(300), || {
            let left = OrderedMutex::new(1, "left-hand", ());
            let _held = left.lock();
            crate::note("took the left hand, now asking for the right");
            Watch::new(false).wait("the right hand", Duration::from_secs(600), |v| *v);
        })
        .unwrap_err();
        assert!(report.contains("kit locks held") && report.contains("left-hand"), "{report}");
        assert!(report.contains("the right hand") && report.contains("took the left hand"), "{report}");
        assert!(report.contains("unwound"), "the stuck wait was ended, the thread is not left behind: {report}");
    }
}
