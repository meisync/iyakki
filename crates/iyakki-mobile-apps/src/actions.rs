//! The row-to-call map for Run or Open on the feature browser (F-MOB-187, EXPERIMENTAL, ADDITIVE): which feature rows the computer offers a
//! call for, and through which of the core's own calls. The map is plain text the computer keeps, one line a row: `ROW-ID<TAB>label<TAB>call`.
//! A row is offered only when the core's [`Runner`] KNOWS the call (so a stale map never shows a dead button), and running goes through that
//! runner, which is the core's own call and asks its own approval. A computer with no map and no runner offers nothing, exactly as before.
//! What goes in the map and which calls the runner knows are the computer's own decision (the owner's), not this crate's.

use crate::features::FeaturePort;
use iyakki_ui_sdk::work::WorkError;

/// The most lines of a map, the longest label and call.
pub const MAX_ENTRIES: usize = 200;
pub const MAX_LABEL: usize = 40;
pub const MAX_CALL: usize = 64;

/// The core's side of Run: the calls it knows and a way to run one as the signed-in person (with its own approval card).
pub trait Runner {
    fn knows(&self, call: &str) -> bool;
    fn run(&mut self, call: &str) -> Result<String, WorkError>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionMap {
    entries: Vec<(String, String, String)>,
}

fn row_id_ok(s: &str) -> bool {
    s.starts_with("F-") && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn call_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_CALL && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | ':' | '-'))
}

fn label_ok(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= MAX_LABEL && !s.chars().any(|c| c.is_control())
}

impl ActionMap {
    /// Read the lines; a line that is not safe or not a row is dropped, the first line of a row wins, at most 200 lines are kept.
    pub fn parse(text: &str) -> ActionMap {
        let mut entries: Vec<(String, String, String)> = Vec::new();
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            if let [id, label, call] = f.as_slice() {
                if row_id_ok(id) && label_ok(label) && call_ok(call) && !entries.iter().any(|e| e.0 == *id) && entries.len() < MAX_ENTRIES {
                    entries.push((id.to_string(), label.to_string(), call.to_string()));
                }
            }
        }
        ActionMap { entries }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The label and the call of a row.
    pub fn get(&self, id: &str) -> Option<(&str, &str)> {
        self.entries.iter().find(|e| e.0 == id).map(|e| (e.1.as_str(), e.2.as_str()))
    }
}

/// A [`FeaturePort`] that takes the matrix from another port and adds Run or Open from the map through the core's runner.
pub struct MapFeatures<'a> {
    inner: &'a mut dyn FeaturePort,
    map: &'a ActionMap,
    runner: &'a mut dyn Runner,
}

impl<'a> MapFeatures<'a> {
    pub fn new(inner: &'a mut dyn FeaturePort, map: &'a ActionMap, runner: &'a mut dyn Runner) -> MapFeatures<'a> {
        MapFeatures { inner, map, runner }
    }
}

impl FeaturePort for MapFeatures<'_> {
    fn matrix(&mut self) -> Result<String, WorkError> {
        self.inner.matrix()
    }
    fn action(&mut self, id: &str) -> Option<String> {
        let (label, call) = self.map.get(id)?;
        self.runner.knows(call).then(|| label.to_string())
    }
    fn act(&mut self, id: &str) -> Result<String, WorkError> {
        let Some((_, call)) = self.map.get(id) else { return Err(WorkError::Refused("The core offers no call for this feature.".into())) };
        if !self.runner.knows(call) {
            return Err(WorkError::Refused("The core no longer offers that call.".into()));
        }
        let call = call.to_string();
        self.runner.run(&call)
    }
}
