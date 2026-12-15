//! The history of the layers (F-UPD-35, docs/development/LAYER-VERSIONS-PLAN.md section 2.5).
//!
//! Every change of a layer is one event on its own line in an append-only file: who, when, from which version to which, by image or
//! by patch, and why a check was overridden. The model is the feature ledger's (`featureledger.rs`): a header line with the schema
//! version, an unknown kind of event kept and written back as it was, an unknown field of a known event kept in `extra`, a torn last
//! line skipped (and cut off before the next append), a higher MAJOR version refused in words. The file is only appended to.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

use crate::featureledger::LedgerError;
use crate::layerrecord::{LayerFile, LayerRecord, Via};

/// The schema version this program writes.
pub const SCHEMA_VERSION: &str = "1.0";
/// The highest MAJOR schema version this program reads.
pub const SCHEMA_MAJOR: u32 = 1;

/// A layer at one point: the version, the short commit and the hash of its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerRef {
    pub version: String,
    pub commit: String,
    pub sha256: String,
}

impl VerRef {
    pub fn of(r: &LayerRecord) -> VerRef {
        VerRef { version: r.version.clone(), commit: r.commit.clone(), sha256: r.sha256.clone() }
    }

    fn words(&self) -> String {
        format!("{} @ {}", self.version, self.commit)
    }
}

/// What kind of change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// A new record came in (an image, a patch, a patch taken away).
    Changed,
    /// A layer went back to the record it had (by a person's rollback or the watchdog).
    RolledBack,
    /// A stored patch that a restart did not apply (KI-3917).
    Lost,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerEvent {
    /// Unix seconds.
    pub at: u64,
    /// A paired computer's name, `admin`, `image`, `watchdog`: never an address.
    pub by: String,
    pub v: String,
    pub kind: Kind,
    pub layer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<VerRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<VerRef>,
    /// `image`, `patch` or `watchdog`.
    pub via: String,
    /// The patch id when `via` is a patch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    /// The questions of the check that a developer computer answered yes (empty: none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overridden: Vec<String>,
    /// Why: the override reason, or the cause of a rollback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl LayerEvent {
    pub fn new(at: u64, by: &str, kind: Kind, layer: &str, via: &str) -> LayerEvent {
        LayerEvent { at, by: by.into(), v: SCHEMA_VERSION.into(), kind, layer: layer.into(), from: None, to: None, via: via.into(), patch: None, overridden: vec![], reason: None, extra: Map::new() }
    }
}

/// One line of the file: an event this program knows, or one it keeps as it is.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Known(LayerEvent),
    Unknown(Value),
}

fn io_err(e: std::io::Error) -> LedgerError {
    LedgerError::Io(e.to_string())
}

fn major_of(v: &str) -> Option<u32> {
    v.split('.').next().and_then(|m| m.parse().ok())
}

fn header_line() -> String {
    serde_json::to_string(&serde_json::json!({"ledger": "layer-events", "v": SCHEMA_VERSION})).expect("a header serialises")
}

fn entry_from(value: Value) -> Result<Entry, LedgerError> {
    let v = value.get("v").and_then(Value::as_str).unwrap_or("");
    if major_of(v).map_or(true, |m| m > SCHEMA_MAJOR) {
        return Err(LedgerError::NewerSchema { found: v.to_string() });
    }
    match serde_json::from_value::<LayerEvent>(value.clone()) {
        Ok(e) => Ok(Entry::Known(e)),
        // a kind of event a newer minor version writes: kept, shown as "another kind of change", written back as it was
        Err(_) if value.get("kind").and_then(Value::as_str).is_some() && value.get("layer").is_some() => Ok(Entry::Unknown(value)),
        Err(e) => Err(LedgerError::Malformed(e.to_string())),
    }
}

fn entry_json(e: &Entry) -> Value {
    match e {
        Entry::Known(k) => serde_json::to_value(k).expect("a layer event serialises"),
        Entry::Unknown(v) => v.clone(),
    }
}

/// Read the whole history. A file that is not there is an empty history; a torn last line is skipped; a damaged middle line, or a
/// newer major version, is an error in words (nothing is changed).
pub fn read(path: &Path) -> Result<Vec<Entry>, LedgerError> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(io_err(e)),
    };
    let text = String::from_utf8(bytes).map_err(|_| LedgerError::Malformed("the layer history is not UTF-8".into()))?;
    let clean_end = text.is_empty() || text.ends_with('\n');
    let segments: Vec<&str> = text.split('\n').collect();
    let last = segments.len() - 1;
    let mut out = Vec::new();
    for (i, seg) in segments.iter().enumerate() {
        if seg.is_empty() {
            continue;
        }
        let is_tail = i == last && !clean_end;
        let value: Value = match serde_json::from_str(seg) {
            Ok(v) => v,
            Err(_) if is_tail => continue,
            Err(why) => return Err(LedgerError::Corrupt { line: i + 1, why: why.to_string() }),
        };
        if i == 0 && value.get("ledger").is_some() {
            let v = value.get("v").and_then(Value::as_str).unwrap_or("");
            if major_of(v).map_or(true, |m| m > SCHEMA_MAJOR) {
                return Err(LedgerError::NewerSchema { found: v.to_string() });
            }
            continue;
        }
        match entry_from(value) {
            Ok(e) => out.push(e),
            Err(LedgerError::NewerSchema { found }) => return Err(LedgerError::NewerSchema { found }),
            Err(_) if is_tail => continue,
            Err(why) => return Err(LedgerError::Corrupt { line: i + 1, why: why.to_string() }),
        }
    }
    Ok(out)
}

/// Add one entry: one write for the whole line (the header first on a new file), then fsync. A torn tail is cut off first.
pub fn append(path: &Path, entry: &Entry) -> Result<(), LedgerError> {
    use std::io::Write;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(io_err)?;
    }
    let existing = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(io_err(e)),
    };
    // refuse to write into a file a newer program wrote
    if !existing.is_empty() {
        read(path)?;
    }
    let keep = if existing.is_empty() || existing.ends_with(b"\n") { existing.len() } else { existing.iter().rposition(|b| *b == b'\n').map_or(0, |p| p + 1) };
    let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(path).map_err(io_err)?;
    f.set_len(keep as u64).map_err(io_err)?;
    let mut line = String::new();
    if keep == 0 {
        line.push_str(&header_line());
        line.push('\n');
    }
    line.push_str(&serde_json::to_string(&entry_json(entry)).expect("an entry serialises"));
    line.push('\n');
    use std::io::Seek;
    f.seek(std::io::SeekFrom::End(0)).map_err(io_err)?;
    f.write_all(line.as_bytes()).and_then(|_| f.sync_all()).map_err(io_err)
}

/// The events this program knows, in order.
pub fn known(entries: &[Entry]) -> Vec<&LayerEvent> {
    entries.iter().filter_map(|e| if let Entry::Known(k) = e { Some(k) } else { None }).collect()
}

fn age(secs: u64) -> String {
    if secs < 3600 {
        format!("{} min ago", secs / 60)
    } else if secs < 86400 {
        format!("{} h ago", secs / 3600)
    } else {
        format!("{} d ago", secs / 86400)
    }
}

/// One line per entry, newest first: when, who, what changed, how, and why a check was overridden.
pub fn describe(entries: &[Entry], now: u64) -> Vec<String> {
    let mut lines: Vec<String> = entries
        .iter()
        .map(|e| match e {
            Entry::Unknown(v) => format!("another kind of change ({}) on layer {} that this IYAKKI does not describe; it is kept", v["kind"].as_str().unwrap_or("?"), v["layer"].as_str().unwrap_or("?")),
            Entry::Known(k) => {
                let from = k.from.as_ref().map_or("nothing recorded".to_string(), VerRef::words);
                let to = k.to.as_ref().map_or("removed".to_string(), VerRef::words);
                let how = match (k.via.as_str(), &k.patch) {
                    ("patch", Some(p)) => format!("patch {p}"),
                    (v, _) => v.to_string(),
                };
                let what = match k.kind {
                    Kind::Changed => format!("{} changed from {from} to {to}", k.layer),
                    Kind::RolledBack => format!("{} went back from {from} to {to}", k.layer),
                    Kind::Lost => format!("{} patch was lost: {to} was stored but a restart did not apply it", k.layer),
                };
                let mut s = format!("{} by {}: {what} (via {how})", age(now.saturating_sub(k.at)), k.by);
                if !k.overridden.is_empty() {
                    s.push_str(&format!("; check overridden ({}){}", k.overridden.join("; "), k.reason.as_ref().map(|r| format!(": {r}")).unwrap_or_default()));
                } else if let Some(r) = &k.reason {
                    s.push_str(&format!("; {r}"));
                }
                s
            }
        })
        .collect();
    lines.reverse();
    lines
}

/// The events an image adds: the records the system started with, compared with the last record the history knows for each layer.
/// A layer seen for the first time is recorded (from nothing); a layer whose record is not what the history ended on is a change.
/// Only layers whose record came with the image are looked at; a record a patch made is written by the patch.
pub fn observe_image(entries: &[Entry], current: &LayerFile, at: u64) -> Vec<LayerEvent> {
    let mut out = Vec::new();
    for l in &current.layers {
        if l.via != Via::Image {
            continue;
        }
        let last = known(entries).into_iter().rev().find(|e| e.layer == l.layer).and_then(|e| e.to.clone());
        let now = VerRef::of(l);
        if last.as_ref() == Some(&now) {
            continue;
        }
        let mut e = LayerEvent::new(at, "image", Kind::Changed, &l.layer, "image");
        e.from = last;
        e.to = Some(now);
        out.push(e);
    }
    out
}

#[cfg(test)]
#[path = "layerhistory_tests.rs"]
mod tests;
