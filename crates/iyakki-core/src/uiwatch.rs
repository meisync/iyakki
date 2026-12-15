//! The last resort after the supervisor gave up on the UI program (F-SDK-721, docs/development/UI-OS-SPLIT-PLAN.md): a bounded retry with a growing
//! pause, an audit line for every step and the status file `dev state` shows, in place of the shell as a thread of the core (an image built without the
//! shell thread has none). The rules and the file are in `iyakki_core_local::uilastresort`; this is the watch thread's state machine. The clock is
//! passed in, so a test needs no sleep. Never a silent loop: every give-up, wait and end is a line, and a status file that cannot be written is a line too.

use std::path::PathBuf;

use iyakki_core_local::uilastresort::{self as lr, Phase, Step};

use crate::helpers::Audit;

/// What the watch thread does after [`LastResort::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// Start the program again (the round of the last resort).
    StartAgain { round: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Up,
    Waiting { round: u32, until: u64 },
    Stopped,
}

pub struct LastResort {
    plan: lr::Plan,
    stage: Stage,
    file: PathBuf,
    audit: Audit,
    program: String,
}

impl LastResort {
    /// Starts in the "running" stage and writes that status (a status left by an earlier core of the same boot is replaced).
    pub fn new(file: PathBuf, audit: Audit, program: &str, now: u64) -> LastResort {
        let mut me = LastResort { plan: lr::Plan::new(), stage: Stage::Up, file, audit, program: program.to_string() };
        me.plan.started(now);
        me.put(Phase::Running { round: 0 }, now);
        me
    }

    fn put(&self, phase: Phase, now: u64) {
        if let Err(e) = lr::write(&self.file, &lr::Status { phase, since_unix: now }) {
            // never silent: this line is the only trace if the status file cannot be written
            (self.audit)("ui-last-resort-status-failed", &e);
        }
    }

    /// One look at the program: `gave_up` is the supervisor's word. Returns what to do.
    pub fn tick(&mut self, now: u64, gave_up: bool) -> Action {
        match self.stage {
            Stage::Up if gave_up => {
                let step = self.plan.gave_up(now);
                let (event, detail) = lr::audit_words(&step, &self.program);
                (self.audit)(event, &detail);
                match step {
                    Step::Retry { round, pause_secs } => {
                        self.stage = Stage::Waiting { round, until: now + pause_secs };
                        self.put(Phase::Waiting { round, next_try_unix: now + pause_secs }, now);
                    }
                    Step::Exhausted => {
                        self.stage = Stage::Stopped;
                        self.put(Phase::Exhausted, now);
                    }
                }
                Action::Nothing
            }
            Stage::Waiting { round, until } if now >= until => {
                self.stage = Stage::Up;
                self.plan.started(now);
                self.put(Phase::Running { round }, now);
                Action::StartAgain { round }
            }
            _ => Action::Nothing,
        }
    }

    /// A person's hot push started the program from another file: the count begins again, also out of the stopped stage.
    pub fn pushed(&mut self, now: u64) {
        self.plan = lr::Plan::new();
        self.plan.started(now);
        self.stage = Stage::Up;
        self.put(Phase::Running { round: 0 }, now);
    }

    /// All rounds are used: the watch thread only waits for a push.
    pub fn stopped(&self) -> bool {
        self.stage == Stage::Stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Lines = Arc<Mutex<Vec<String>>>;

    fn audit() -> (Audit, Lines) {
        let lines: Lines = Arc::default();
        let l2 = lines.clone();
        (Arc::new(move |e, d| l2.lock().unwrap().push(format!("{e} {d}"))), lines)
    }

    fn rig(tag: &str) -> (LastResort, PathBuf, Lines) {
        let dir = std::env::temp_dir().join(format!("iyakki-core-lr-{tag}-{}", std::process::id()));
        let file = dir.join("ui").join("last-resort.json");
        let (a, lines) = audit();
        (LastResort::new(file.clone(), a, "iyakki-ui", 1000), file, lines)
    }

    fn clean(file: &std::path::Path) {
        let _ = std::fs::remove_dir_all(file.parent().and_then(|p| p.parent()).unwrap());
    }

    /// The program is given up on, waited for, started again, and after the last round the core stops and says so; every step is a loud line.
    #[test]
    fn a_program_given_up_on_is_started_again_in_bounded_rounds_and_then_the_core_says_it_stopped() {
        let (mut w, file, lines) = rig("rounds");
        assert_eq!(lr::read(&file).unwrap().phase, Phase::Running { round: 0 }, "the status exists from the start");
        let mut now = 1000;
        for round in 1..=lr::ROUNDS {
            assert_eq!(w.tick(now, false), Action::Nothing, "a running program is left alone");
            assert_eq!(w.tick(now, true), Action::Nothing, "given up: wait first");
            let pause = lr::pause_secs(round);
            assert_eq!(lr::read(&file).unwrap().phase, Phase::Waiting { round, next_try_unix: now + pause });
            assert_eq!(w.tick(now + pause - 1, true), Action::Nothing, "not before the pause is over");
            now += pause;
            assert_eq!(w.tick(now, true), Action::StartAgain { round });
            assert_eq!(lr::read(&file).unwrap().phase, Phase::Running { round });
            now += 1; // it crashes again within seconds
        }
        assert_eq!(w.tick(now, true), Action::Nothing, "the give-up after the last round: no start");
        assert!(w.stopped());
        assert_eq!(lr::read(&file).unwrap().phase, Phase::Exhausted);
        assert_eq!(w.tick(now + 10_000, true), Action::Nothing, "and it stays stopped");
        let l = lines.lock().unwrap();
        assert_eq!(l.iter().filter(|x| x.starts_with("ui-last-resort ")).count(), lr::ROUNDS as usize, "one loud line per round: {l:?}");
        assert_eq!(l.iter().filter(|x| x.starts_with("ui-last-resort-exhausted")).count(), 1, "one loud end: {l:?}");
        clean(&file);
    }

    /// A hot push of the program starts the count again, also after the core stopped trying.
    #[test]
    fn a_hot_push_after_the_end_starts_the_count_again() {
        let (mut w, file, _lines) = rig("push");
        let mut now = 1000;
        for _ in 0..lr::ROUNDS {
            w.tick(now, true);
            now += 1000;
            w.tick(now, true);
        }
        w.tick(now, true);
        assert!(w.stopped());
        w.pushed(now);
        assert!(!w.stopped());
        assert_eq!(lr::read(&file).unwrap().phase, Phase::Running { round: 0 });
        assert_eq!(w.tick(now, true), Action::Nothing);
        assert_eq!(lr::read(&file).unwrap().phase, Phase::Waiting { round: 1, next_try_unix: now + lr::pause_secs(1) }, "round one again");
        clean(&file);
    }

    /// A program that ran healthy for a while before it was given up on again starts at round one, not where the last failures stopped.
    #[test]
    fn a_program_that_ran_a_long_time_gets_round_one_again() {
        let (mut w, file, _lines) = rig("healthy");
        w.tick(1000, true);
        assert_eq!(w.tick(1000 + lr::pause_secs(1), true), Action::StartAgain { round: 1 });
        let later = 1000 + lr::pause_secs(1) + lr::HEALTHY_SECS;
        w.tick(later, true);
        assert_eq!(lr::read(&file).unwrap().phase, Phase::Waiting { round: 1, next_try_unix: later + lr::pause_secs(1) });
        clean(&file);
    }

    /// A status file that cannot be written is said loudly, and the retry still happens.
    #[test]
    fn an_unwritable_status_file_is_reported_and_the_retry_goes_on() {
        let dir = std::env::temp_dir().join(format!("iyakki-core-lr-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ui"), "in the way").unwrap();
        let (a, lines) = audit();
        let mut w = LastResort::new(dir.join("ui").join("last-resort.json"), a, "iyakki-ui", 5);
        w.tick(6, true);
        assert_eq!(w.tick(6 + lr::pause_secs(1), true), Action::StartAgain { round: 1 });
        let l = lines.lock().unwrap();
        assert!(l.iter().any(|x| x.starts_with("ui-last-resort-status-failed")), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("ui-last-resort ")), "{l:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
