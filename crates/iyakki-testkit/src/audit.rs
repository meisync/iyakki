//! What the core DID, as a tape (docs/development/TEST-FRAMEWORK.md, rule 4). A test of a real component asserts on the component's own
//! audit trail and not on what a hand-written mock was told: the tape records every audit event (through the hook the component offers,
//! or by reading its audit log file), can be waited on without polling, is printed in every failure report (the last 50 events), and can be
//! kept in a file and compared with a later run (record and replay).

use crate::sync::Watch;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// One audit event: its place on the tape, the virtual time, the kind (`vault.unlock`) and the detail line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEvent {
    pub seq: u64,
    pub at_ms: u64,
    pub kind: String,
    pub detail: String,
}

/// The tape. Clones share it.
#[derive(Clone)]
pub struct AuditTape {
    events: Arc<Watch<Vec<AuditEvent>>>,
    clock: crate::TestClock,
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

impl std::fmt::Debug for AuditTape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AuditTape({} events)", self.events.get().len())
    }
}

impl AuditTape {
    pub fn new(clock: crate::TestClock) -> AuditTape {
        AuditTape { events: Arc::new(Watch::new(Vec::new())), clock }
    }

    /// Records one event (and wakes whoever waits for it).
    pub fn record(&self, kind: &str, detail: &str) {
        let at_ms = self.clock.now_ms();
        self.events.update(|v| {
            let seq = v.len() as u64 + 1;
            v.push(AuditEvent { seq, at_ms, kind: kind.to_string(), detail: detail.to_string() });
        });
    }

    /// The hook to give a component that reports its audit lines as `(kind, detail)`.
    pub fn sink(&self) -> Arc<dyn Fn(&str, &str) + Send + Sync> {
        let t = self.clone();
        Arc::new(move |k, d| t.record(k, d))
    }

    /// Reads the lines of an audit log file that are not on the tape yet (a component that only writes a file). A line is one event: the
    /// kind is its first word that holds a dot (`vault.unlock`), else `log`. Returns how many were added.
    pub fn ingest_log(&self, path: &Path) -> usize {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let have = self.events.get().iter().filter(|e| e.detail.starts_with("log:")).count();
        let fresh: Vec<&str> = text.lines().skip(have).collect();
        for l in &fresh {
            let kind = l.split(|c: char| c.is_whitespace() || c == '"' || c == ',').find(|w| w.contains('.') && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-') && !w.starts_with('.') && !w.ends_with('.') && w.chars().any(|c| c.is_ascii_alphabetic())).unwrap_or("log");
            self.record(kind, &format!("log:{l}"));
        }
        fresh.len()
    }

    pub fn events(&self) -> Vec<AuditEvent> {
        self.events.get()
    }

    /// The kinds, in order.
    pub fn kinds(&self) -> Vec<String> {
        self.events.get().into_iter().map(|e| e.kind).collect()
    }

    /// The last `n` events as lines (for the failure report).
    pub fn last(&self, n: usize) -> Vec<String> {
        let v = self.events.get();
        v.iter().skip(v.len().saturating_sub(n)).map(|e| format!("#{} at {} ms {}: {}", e.seq, e.at_ms, e.kind, e.detail)).collect()
    }

    /// Parks until an event of `kind` whose detail contains `part` is on the tape; returns it. Woken by the recording itself.
    pub fn wait_for(&self, kind: &str, part: &str, budget: Duration) -> AuditEvent {
        let found = |v: &Vec<AuditEvent>| v.iter().find(|e| e.kind == kind && e.detail.contains(part)).cloned();
        let v = self.events.wait(&format!("the audit event {kind} ({part})"), budget, |v| found(v).is_some());
        found(&v).expect("the wait returned because it is there")
    }

    /// Keeps the tape in a file (one event a line: seq, time, kind, detail, tab separated).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text: String = self.events.get().iter().map(|e| format!("{}\t{}\t{}\t{}\n", e.seq, e.at_ms, esc(&e.kind), esc(&e.detail))).collect();
        std::fs::write(path, text)
    }

    /// Reads a kept tape.
    pub fn load(path: &Path) -> std::io::Result<Vec<AuditEvent>> {
        let text = std::fs::read_to_string(path)?;
        Ok(text
            .lines()
            .filter_map(|l| {
                let mut w = l.splitn(4, '\t');
                Some(AuditEvent { seq: w.next()?.parse().ok()?, at_ms: w.next()?.parse().ok()?, kind: unesc(w.next()?), detail: unesc(w.next().unwrap_or("")) })
            })
            .collect())
    }

    /// Replay: does this run's tape say the same as a kept one? `Err` names the first event that differs (kind and detail; the times are
    /// compared too, they are virtual). The words a person needs to see what the core did differently.
    pub fn same_as(&self, kept: &[AuditEvent]) -> Result<(), String> {
        let now = self.events.get();
        for (i, (a, b)) in now.iter().zip(kept).enumerate() {
            if a != b {
                return Err(format!("the audit tape differs at event {}: this run {:?} {:?} at {} ms, the kept run {:?} {:?} at {} ms", i + 1, a.kind, a.detail, a.at_ms, b.kind, b.detail, b.at_ms));
            }
        }
        if now.len() != kept.len() {
            return Err(format!("the audit tape has {} event(s), the kept run has {}; the first extra one: {:?}", now.len(), kept.len(), now.get(kept.len()).or_else(|| kept.get(now.len())).map(|e| format!("{} {}", e.kind, e.detail))));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tape_records_wakes_a_waiter_is_kept_and_compared_and_reads_a_log_file() {
        let clock = crate::TestClock::new(5_000);
        let tape = AuditTape::new(clock.clone());
        let t2 = tape.clone();
        let c2 = clock.clone();
        let core = std::thread::spawn(move || {
            t2.events.wait_for_waiters(1, "the test to wait", crate::BUDGET);
            (t2.sink())("vault.unlock", "alice\topened her vault");
            c2.advance(Duration::from_millis(250));
            t2.record("session.start", "alice signed in\nfrom the screen");
        });
        let e = tape.wait_for("session.start", "alice", crate::BUDGET);
        core.join().unwrap();
        assert_eq!((e.seq, e.at_ms), (2, 5_250));
        assert_eq!(tape.kinds(), vec!["vault.unlock", "session.start"]);
        let root = crate::root::TestRoot::new("tape");
        tape.save(&root.join("tape.tsv")).unwrap();
        let kept = AuditTape::load(&root.join("tape.tsv")).unwrap();
        assert_eq!(kept, tape.events(), "tabs and line breaks survive the file");
        tape.same_as(&kept).unwrap();
        tape.record("vault.lock", "alice");
        assert!(tape.same_as(&kept).unwrap_err().contains("3 event(s)"));
        let other = AuditTape::new(crate::TestClock::new(5_000));
        other.record("vault.unlock", "bob opened his vault");
        assert!(other.same_as(&kept).unwrap_err().contains("differs at event 1"));
        // a component that only writes a log file
        std::fs::write(root.join("audit.log"), "2026-01-01 alice fw.rule.add port 22\nplain words\n").unwrap();
        let log = AuditTape::new(clock);
        assert_eq!((log.ingest_log(&root.join("audit.log")), log.ingest_log(&root.join("audit.log"))), (2, 0));
        assert_eq!(log.kinds(), vec!["fw.rule.add", "log"]);
        assert_eq!(log.last(1).len(), 1);
    }
}
