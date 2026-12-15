//! The last resort of the UI program (F-SDK-721, docs/development/UI-OS-SPLIT-PLAN.md): when the core's supervisor has given up on `iyakki-ui` after six
//! quick crashes, the core no longer starts the shell as a thread of its own (an image without the shell thread has none to start). It starts the
//! program again, a bounded number of times, with a growing pause, says so loudly each time, and keeps a status file that `dev state` shows. After the last
//! round it stops and says that too: never a silent loop, never a silent end.
//!
//! The pure parts (the plan, the status text, the file) live here so the core and the agent share them and a test needs no process: the core's watch
//! thread does the sleeping and the starting.

use std::path::Path;

/// The status file the core writes and `dev state` reads (the `/run` folder of the UI socket).
pub const STATUS_FILE: &str = "/run/iyakki/ui/last-resort.json";
/// How many rounds (each: a pause, then a start with the supervisor's six quick tries) before the core stops trying.
pub const ROUNDS: u32 = 5;
/// A program that has run this long since its last start is healthy again: the rounds count from zero.
pub const HEALTHY_SECS: u64 = 120;
const PAUSES: [u64; ROUNDS as usize] = [30, 60, 120, 300, 600];

/// The pause before round `round` (1 to [`ROUNDS`]); a round outside the range gets the nearest pause.
pub fn pause_secs(round: u32) -> u64 {
    PAUSES[(round.clamp(1, ROUNDS) - 1) as usize]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// The program runs (`round` 0: the first start of this boot; more: after that many last-resort rounds).
    Running { round: u32 },
    /// Given up on; the next start is at `next_try_unix`.
    Waiting { round: u32, next_try_unix: u64 },
    /// All rounds are used: the core keeps running without a screen until a person acts.
    Exhausted,
    /// The image has no UI program and no shell thread: nothing to start.
    NoProgram,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub phase: Phase,
    pub since_unix: u64,
}

/// What the watch thread does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Wait `pause_secs`, then start the program again.
    Retry { round: u32, pause_secs: u64 },
    /// Stop trying.
    Exhausted,
}

/// The rounds used so far in a run of failures.
#[derive(Debug, Default)]
pub struct Plan {
    round: u32,
    started_unix: u64,
}

impl Plan {
    pub fn new() -> Plan {
        Plan::default()
    }

    /// The program was (re)started at `now`.
    pub fn started(&mut self, now: u64) {
        self.started_unix = now;
    }

    /// The supervisor gave up at `now`: the next step. A program that ran for [`HEALTHY_SECS`] since its start first resets the rounds.
    pub fn gave_up(&mut self, now: u64) -> Step {
        if self.started_unix != 0 && now.saturating_sub(self.started_unix) >= HEALTHY_SECS {
            self.round = 0;
        }
        if self.round >= ROUNDS {
            return Step::Exhausted;
        }
        self.round += 1;
        Step::Retry { round: self.round, pause_secs: pause_secs(self.round) }
    }
}

/// The status as one JSON object.
pub fn to_json(s: &Status) -> String {
    let (word, round, next) = match &s.phase {
        Phase::Running { round } => ("running", *round, 0),
        Phase::Waiting { round, next_try_unix } => ("waiting", *round, *next_try_unix),
        Phase::Exhausted => ("exhausted", ROUNDS, 0),
        Phase::NoProgram => ("no-program", 0, 0),
    };
    serde_json::json!({ "state": word, "round": round, "rounds": ROUNDS, "next_try_unix": next, "since_unix": s.since_unix }).to_string()
}

/// The status of a file's text; None for text that is not one (a damaged file is not trusted).
pub fn from_json(text: &str) -> Option<Status> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let round = u32::try_from(v["round"].as_u64()?).ok()?;
    let phase = match v["state"].as_str()? {
        "running" => Phase::Running { round },
        "waiting" => Phase::Waiting { round, next_try_unix: v["next_try_unix"].as_u64()? },
        "exhausted" => Phase::Exhausted,
        "no-program" => Phase::NoProgram,
        _ => return None,
    };
    Some(Status { phase, since_unix: v["since_unix"].as_u64()? })
}

/// Write the status (a temporary file, then a rename, so a reader never sees half of it). A failure is returned, never hidden.
pub fn write(path: &Path, s: &Status) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, to_json(s)).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The status in a file; None when there is none (the program never gave up) or it is damaged.
pub fn read(path: &Path) -> Option<Status> {
    from_json(&std::fs::read_to_string(path).ok()?)
}

/// A row for `dev state`: the state word and one plain line.
pub fn row(s: &Status, now: u64) -> (&'static str, String) {
    match &s.phase {
        Phase::Running { round: 0 } => ("running", "the UI program runs".into()),
        Phase::Running { round } => ("running", format!("the UI program was started again after last-resort round {round} of {ROUNDS}")),
        Phase::Waiting { round, next_try_unix } => ("waiting", format!("the UI program crashed repeatedly: last-resort round {round} of {ROUNDS}, next start in {} s", next_try_unix.saturating_sub(now))),
        Phase::Exhausted => ("failed", format!("the UI program crashed repeatedly and all {ROUNDS} last-resort rounds are used: the screen stays dark; the core and the remote tools still run; restart the UI program or reboot")),
        Phase::NoProgram => ("missing", "this image has no UI program and no shell thread: there is no screen to start".into()),
    }
}

/// The core's loud words for a step, as (event, detail) for its audit line.
pub fn audit_words(step: &Step, program: &str) -> (&'static str, String) {
    match step {
        Step::Retry { round, pause_secs } => ("ui-last-resort", format!("{program} was given up on after repeated quick crashes; round {round} of {ROUNDS}: starting it again in {pause_secs} s")),
        Step::Exhausted => ("ui-last-resort-exhausted", format!("{program} crashed in all {ROUNDS} last-resort rounds; the core stops starting it and keeps running without a screen")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pauses_grow_and_the_rounds_are_bounded() {
        let mut p = Plan::new();
        p.started(1000);
        let mut pauses = Vec::new();
        for r in 1..=ROUNDS {
            assert_eq!(p.gave_up(1000 + u64::from(r)), Step::Retry { round: r, pause_secs: pause_secs(r) });
            pauses.push(pause_secs(r));
        }
        assert!(pauses.windows(2).all(|w| w[0] < w[1]), "the pause grows every round: {pauses:?}");
        assert_eq!(p.gave_up(1100), Step::Exhausted, "after the last round the core stops");
        assert_eq!(p.gave_up(1101), Step::Exhausted, "and stays stopped, loudly");
        assert_eq!(pause_secs(0), pause_secs(1));
        assert_eq!(pause_secs(99), pause_secs(ROUNDS));
    }

    #[test]
    fn a_program_that_ran_healthy_starts_the_count_again() {
        let mut p = Plan::new();
        p.started(1000);
        assert!(matches!(p.gave_up(1010), Step::Retry { round: 1, .. }));
        assert!(matches!(p.gave_up(1020), Step::Retry { round: 2, .. }));
        p.started(2000);
        assert!(matches!(p.gave_up(2000 + HEALTHY_SECS), Step::Retry { round: 1, .. }), "it ran long enough: round one again");
        p.started(5000);
        assert!(matches!(p.gave_up(5000 + HEALTHY_SECS - 1), Step::Retry { round: 2, .. }), "one second short: the count goes on");
    }

    #[test]
    fn the_status_survives_its_file_and_a_damaged_file_is_not_trusted() {
        let dir = std::env::temp_dir().join(format!("iyakki-lr-{}", std::process::id()));
        let f = dir.join("ui").join("last-resort.json");
        assert_eq!(read(&f), None, "no file: the program never gave up");
        for phase in [Phase::Running { round: 0 }, Phase::Running { round: 2 }, Phase::Waiting { round: 3, next_try_unix: 5000 }, Phase::Exhausted, Phase::NoProgram] {
            let s = Status { phase, since_unix: 4000 };
            write(&f, &s).unwrap();
            let back = read(&f).expect("read back");
            // the exhausted status carries the round count of the plan, the others their own
            assert_eq!(back.phase, s.phase);
            assert_eq!(from_json(&to_json(&s)), Some(s));
        }
        std::fs::write(&f, "{\"state\":\"waiting\",\"round\":1,\"since_unix\":1}").unwrap();
        assert_eq!(read(&f), None, "a waiting status without its next time is damaged");
        std::fs::write(&f, "{\"state\":\"surprise\",\"round\":1,\"since_unix\":1}").unwrap();
        assert_eq!(read(&f), None);
        std::fs::write(&f, "not json").unwrap();
        assert_eq!(read(&f), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_status_that_cannot_be_written_says_why() {
        let dir = std::env::temp_dir().join(format!("iyakki-lr-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file_in_the_way = dir.join("ui");
        std::fs::write(&file_in_the_way, "x").unwrap();
        let e = write(&file_in_the_way.join("last-resort.json"), &Status { phase: Phase::Exhausted, since_unix: 1 }).unwrap_err();
        assert!(e.contains("ui"), "the error names the path: {e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_phase_has_a_plain_row_and_the_failed_ones_say_what_to_do() {
        let at = |phase| row(&Status { phase, since_unix: 0 }, 100);
        assert_eq!(at(Phase::Running { round: 0 }).0, "running");
        assert!(at(Phase::Running { round: 2 }).1.contains("round 2 of 5"));
        let (w, d) = at(Phase::Waiting { round: 1, next_try_unix: 130 });
        assert_eq!(w, "waiting");
        assert!(d.contains("next start in 30 s") && d.contains("round 1 of 5"), "{d}");
        assert!(row(&Status { phase: Phase::Waiting { round: 1, next_try_unix: 50 }, since_unix: 0 }, 100).1.contains("in 0 s"), "a past time never underflows");
        let (w, d) = at(Phase::Exhausted);
        assert_eq!(w, "failed");
        assert!(d.contains("screen stays dark") && d.contains("reboot"), "{d}");
        assert_eq!(at(Phase::NoProgram).0, "missing");
    }

    #[test]
    fn the_audit_words_are_loud_and_name_the_round() {
        let (e, d) = audit_words(&Step::Retry { round: 2, pause_secs: 60 }, "iyakki-ui");
        assert_eq!(e, "ui-last-resort");
        assert!(d.contains("round 2 of 5") && d.contains("60 s") && d.contains("iyakki-ui"), "{d}");
        let (e, d) = audit_words(&Step::Exhausted, "iyakki-ui");
        assert_eq!(e, "ui-last-resort-exhausted");
        assert!(d.contains("without a screen"), "{d}");
    }
}
