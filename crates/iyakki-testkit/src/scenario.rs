//! Device scenarios under the same rules (docs/development/TEST-FRAMEWORK.md, rule 5e). A scenario drives something the test does not
//! own (a real computer over the developer link, a QEMU guest): there is no producer signal to park on, so its waits look at the device
//! again after a pause. The rules still hold: every wait has a name and a budget, the pause goes through a [`Pace`] (the real clock on a
//! device run, a [`crate::TestClock`] in the scenario layer's own tests, which therefore wait for nothing), and a failure says which
//! step failed, what the device last showed and what the steps before took.

use crate::clock::Pace;
use std::time::Duration;

/// What a scenario can ask of the thing it drives.
pub trait Device {
    /// What the device shows now (the app in front, the focus, a status word), or why it could not be asked.
    fn state(&self) -> Result<String, String>;
}

/// A named list of steps against a device.
pub struct Scenario<'a> {
    name: String,
    pace: &'a dyn Pace,
    /// How long to let pass between two looks at the device.
    pub look_every: Duration,
    done: Vec<(String, u64)>,
}

impl<'a> Scenario<'a> {
    pub fn new(name: &str, pace: &'a dyn Pace) -> Scenario<'a> {
        Scenario { name: name.to_string(), pace, look_every: Duration::from_millis(200), done: Vec::new() }
    }

    /// The steps done so far, with the time each took on the scenario's clock.
    pub fn report(&self) -> String {
        let mut out = vec![format!("scenario {}: {} step(s) done", self.name, self.done.len())];
        out.extend(self.done.iter().enumerate().map(|(i, (what, ms))| format!("  {}. {what} ({ms} ms)", i + 1)));
        out.join("\n")
    }

    /// One step: `f` does it and says `Err(why)` when it did not work. A failed step panics with the scenario's report.
    pub fn step<T>(&mut self, what: &str, f: impl FnOnce(&mut Scenario<'a>) -> Result<T, String>) -> T {
        let t0 = self.pace.now_ms();
        match f(self) {
            Ok(v) => {
                self.done.push((what.to_string(), self.pace.now_ms().saturating_sub(t0)));
                v
            }
            Err(e) => panic!("scenario {}: step {} ({what}) failed: {e}\n{}", self.name, self.done.len() + 1, self.report()),
        }
    }

    /// Looks at the device until `ok(state)` holds, at most `budget` on the scenario's clock. `Err` names `what`, the budget and the
    /// last state seen (or the last reason the device could not be asked).
    pub fn wait_state(&self, dev: &dyn Device, what: &str, budget: Duration, ok: impl Fn(&str) -> bool) -> Result<String, String> {
        let t0 = self.pace.now_ms();
        let mut looks = 0u32;
        loop {
            looks += 1;
            let last = match dev.state() {
                Ok(s) if ok(&s) => return Ok(s),
                Ok(s) => format!("the device showed {s:?}"),
                Err(e) => format!("the device could not be asked: {e}"),
            };
            if self.pace.now_ms().saturating_sub(t0) >= budget.as_millis() as u64 {
                return Err(format!("{what} did not happen within {budget:?} ({looks} look(s)); last: {last}"));
            }
            self.pace.pause(self.look_every);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A device that shows the sign-in screen for its first three looks and the home screen after.
    struct Slow(AtomicU32);
    impl Device for Slow {
        fn state(&self) -> Result<String, String> {
            Ok(if self.0.fetch_add(1, Ordering::SeqCst) < 3 { "signin".into() } else { "home".into() })
        }
    }

    #[test]
    fn a_scenario_waits_on_its_own_clock_names_the_step_that_failed_and_what_the_device_last_showed() {
        let clock = crate::TestClock::new(0);
        let dev = Slow(AtomicU32::new(0));
        let mut s = Scenario::new("sign-in", &clock);
        let shown = s.step("the home screen comes", |s| s.wait_state(&dev, "the home screen", Duration::from_secs(30), |st| st == "home"));
        assert_eq!((shown.as_str(), clock.now_ms()), ("home", 600), "three pauses of 200 ms of virtual time, no real waiting");
        assert!(s.report().contains("1. the home screen comes (600 ms)"));
        let e = s.wait_state(&dev, "the settings page", Duration::from_secs(2), |st| st == "settings").unwrap_err();
        assert!(e.contains("the settings page") && e.contains("2s") && e.contains("the device showed \"home\"") && e.contains("11 look(s)"), "{e}");
        let p = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.step("open Settings", |_| -> Result<(), String> { Err("no such label".into()) }))).unwrap_err();
        let p = crate::watchdog::panic_text(p);
        assert!(p.contains("step 2 (open Settings) failed: no such label") && p.contains("1. the home screen comes"), "{p}");
    }
}
