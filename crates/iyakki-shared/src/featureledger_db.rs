//! The feature ledger's database store (F-IDE-32, slice 7 of `docs/development/FEATURE-LEDGER-PLAN.md`): the same port as the files
//! ([`FeatureStore`]) over ONE TABLE OF EVENTS, and the replay that moves a ledger between stores.
//!
//! WHAT: [`EventTable`] (the table: `feature, seq, event JSON`), [`DbStore`] (the port over any table), [`MemTable`] (the in-memory table for tests), [`replay`]
//! (copy every event of one store into another, once: an event already there is not copied again), [`Backend`] and its small settings file
//! ([`load_backend`], [`save_backend`]: the person's choice, files by default; a database is NAMED, never given, so no password is ever in the file).
//!
//! NOT HERE: a table that talks to PostgreSQL, DuckDB or a SQLite file (those services come from STORE through the core; the first one needs a core
//! database service this repository does not have yet), the Settings switch and its chat tool, and the paired computers sharing one table.
//!
//! HOW TO REMOVE: delete this file, its tests and the two lines in lib.rs.

use std::sync::Mutex;

use crate::featureledger::{check_id, Event, FeatureStore, LedgerError};

/// One table of events: `feature`, the position in that feature (`seq`, from 0) and the event as written.
pub trait EventTable {
    fn insert(&self, feature: &str, seq: usize, event: &Event) -> Result<(), String>;
    /// The events of a feature in `seq` order.
    fn rows(&self, feature: &str) -> Result<Vec<Event>, String>;
    /// The features that have at least one event, sorted.
    fn features(&self) -> Result<Vec<String>, String>;
}

/// The ledger port over a table.
pub struct DbStore<T: EventTable> {
    table: T,
    lock: Mutex<()>,
}

impl<T: EventTable> DbStore<T> {
    pub fn new(table: T) -> DbStore<T> {
        DbStore { table, lock: Mutex::new(()) }
    }
    pub fn table(&self) -> &T {
        &self.table
    }
}

fn terr(e: String) -> LedgerError {
    LedgerError::Io(format!("the table: {e}"))
}

impl<T: EventTable> FeatureStore for DbStore<T> {
    fn append(&self, feature: &str, event: &Event) -> Result<(), LedgerError> {
        check_id(feature)?;
        let _g = self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let seq = self.table.rows(feature).map_err(terr)?.len();
        self.table.insert(feature, seq, event).map_err(terr)
    }
    fn events(&self, feature: &str) -> Result<Vec<Event>, LedgerError> {
        check_id(feature)?;
        self.table.rows(feature).map_err(terr)
    }
    fn features(&self) -> Result<Vec<String>, LedgerError> {
        self.table.features().map_err(terr)
    }
}

/// The in-memory table (tests, the browser preview). `fail_after(n)` makes every insert after the n-th fail, to test a table that breaks half way.
#[derive(Default)]
pub struct MemTable {
    rows: Mutex<std::collections::BTreeMap<String, Vec<Event>>>,
    inserts: Mutex<usize>,
    limit: Mutex<Option<usize>>,
}

impl MemTable {
    pub fn fail_after(&self, n: usize) {
        *self.limit.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = if n == usize::MAX { None } else { Some(n) };
        *self.inserts.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = 0;
    }
}

impl EventTable for MemTable {
    fn insert(&self, feature: &str, seq: usize, event: &Event) -> Result<(), String> {
        let limit = *self.limit.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut n = self.inserts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if limit.is_some_and(|l| *n >= l) {
            return Err("the connection was lost".into());
        }
        *n += 1;
        let mut g = self.rows.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let v = g.entry(feature.to_string()).or_default();
        if v.len() != seq {
            return Err(format!("{feature}: position {seq} is taken (the table holds {})", v.len()));
        }
        v.push(event.clone());
        Ok(())
    }
    fn rows(&self, feature: &str) -> Result<Vec<Event>, String> {
        Ok(self.rows.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(feature).cloned().unwrap_or_default())
    }
    fn features(&self) -> Result<Vec<String>, String> {
        Ok(self.rows.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect())
    }
}

/// What a replay did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplayReport {
    pub features: usize,
    pub copied: usize,
    pub already: usize,
}

/// Copy every event of `from` into `to`, feature by feature, in order. The events `to` already holds for a feature (by position) are not copied
/// again, so a replay can be run twice, or after a failure, and nothing is doubled. A feature whose events in `to` differ from `from`'s at a
/// position that exists in both is refused in words (the two ledgers disagree; nothing is overwritten).
pub fn replay(from: &dyn FeatureStore, to: &dyn FeatureStore) -> Result<ReplayReport, String> {
    let mut r = ReplayReport::default();
    for f in from.features().map_err(|e| e.to_string())? {
        let src = from.events(&f).map_err(|e| e.to_string())?;
        let have = to.events(&f).map_err(|e| e.to_string())?;
        for (i, e) in have.iter().enumerate() {
            if src.get(i).is_some_and(|s| s.to_json() != e.to_json()) {
                return Err(format!("{f}: the two ledgers disagree at event {}; nothing was overwritten", i + 1));
            }
        }
        r.features += 1;
        r.already += have.len().min(src.len());
        for e in src.iter().skip(have.len()) {
            to.append(&f, e).map_err(|e| e.to_string())?;
            r.copied += 1;
        }
    }
    Ok(r)
}

/// Where the person's ledger is kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Backend {
    /// The person's own folder of event files (the default).
    #[default]
    Files,
    /// A database service the person added (named), and the table in it.
    Database { service: String, table: String },
}

/// The file in a person's ledger folder that holds the choice.
pub const BACKEND_FILE: &str = "backend.json";

fn plain_name(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The person's choice; files when the file is missing or cannot be read (never a database by accident).
pub fn load_backend(dir: &std::path::Path) -> Backend {
    let Some(v) = std::fs::read_to_string(dir.join(BACKEND_FILE)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return Backend::Files };
    match (v.get("backend").and_then(|b| b.as_str()), v.get("service").and_then(|s| s.as_str()), v.get("table").and_then(|s| s.as_str())) {
        (Some("database"), Some(s), Some(t)) if plain_name(s, 64) && plain_name(t, 64) => Backend::Database { service: s.into(), table: t.into() },
        _ => Backend::Files,
    }
}

/// Keep the choice. The service and the table are plain names (letters, digits, `- _ .`): a connection string, a password or a piece of SQL is refused.
pub fn save_backend(dir: &std::path::Path, b: &Backend) -> Result<(), String> {
    let body = match b {
        Backend::Files => serde_json::json!({"backend": "files"}),
        Backend::Database { service, table } => {
            if !plain_name(service, 64) {
                return Err("the database service is given by its name from STORE (letters, digits, - _ .), never by an address or a password".into());
            }
            if !plain_name(table, 64) {
                return Err("the table is a plain name (letters, digits, - _ .)".into());
            }
            serde_json::json!({"backend": "database", "service": service, "table": table})
        }
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::write(dir.join(BACKEND_FILE), body.to_string() + "\n").map_err(|e| format!("{}: {e}", dir.join(BACKEND_FILE).display()))
}

#[cfg(test)]
#[path = "featureledger_db_tests.rs"]
mod tests;
