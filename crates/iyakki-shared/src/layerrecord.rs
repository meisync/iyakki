//! Layer records (F-UPD-32, docs/development/LAYER-VERSIONS-PLAN.md): what each layer of the root was built from.
//!
//! The image build writes `/etc/iyakki/layers.json` (one record per layer). This module reads and writes that file,
//! keeps fields it does not know, names mismatches in words (layers built from different commits or profiles, a
//! `requires` that no other layer's `provides` meets) and makes the lines `dev info --layers` shows. Pure data and
//! logic: std, serde and serde_json only.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

/// The schema this code writes and reads. A file with a higher number is refused by name; a lower one is read.
pub const SCHEMA: u32 = 1;

/// A dotted interface number such as `1`, `0.2` or `0.10`. Compared by number: `0.10` is above `0.9`, and `1` equals `1.0`.
#[derive(Clone, Debug)]
pub struct Ver(pub Vec<u64>);

impl Ver {
    pub fn parse(s: &str) -> Result<Ver, String> {
        if s.is_empty() {
            return Err("an interface number is empty".to_string());
        }
        let mut parts = Vec::new();
        for p in s.split('.') {
            let n: u64 = p.parse().map_err(|_| format!("{s} is not an interface number (dotted numbers such as 1 or 0.2)"))?;
            parts.push(n);
        }
        Ok(Ver(parts))
    }
}

impl Ord for Ver {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.0.len().max(other.0.len());
        for i in 0..n {
            let a = self.0.get(i).copied().unwrap_or(0);
            let b = other.0.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => continue,
                o => return o,
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for Ver {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Ver {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Ver {}

impl fmt::Display for Ver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.0.iter().map(|n| n.to_string()).collect();
        write!(f, "{}", parts.join("."))
    }
}

impl Serialize for Ver {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Ver {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Ver, D::Error> {
        let s = String::deserialize(d)?;
        Ver::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// An inclusive range `lo..hi` of interface numbers. Either end may be open (`2..` or `..3`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub lo: Option<Ver>,
    pub hi: Option<Ver>,
}

impl Range {
    pub fn parse(s: &str) -> Result<Range, String> {
        let (lo, hi) = s.split_once("..").ok_or_else(|| format!("{s} is not a range (lo..hi, such as 0.3..0.3)"))?;
        let lo = if lo.is_empty() { None } else { Some(Ver::parse(lo)?) };
        let hi = if hi.is_empty() { None } else { Some(Ver::parse(hi)?) };
        if let (Some(a), Some(b)) = (&lo, &hi) {
            if a > b {
                return Err(format!("{s} is an empty range (the low end is above the high end)"));
            }
        }
        Ok(Range { lo, hi })
    }

    pub fn contains(&self, v: &Ver) -> bool {
        self.lo.as_ref().map_or(true, |lo| v >= lo) && self.hi.as_ref().map_or(true, |hi| v <= hi)
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lo = self.lo.as_ref().map(|v| v.to_string()).unwrap_or_default();
        let hi = self.hi.as_ref().map(|v| v.to_string()).unwrap_or_default();
        write!(f, "{lo}..{hi}")
    }
}

impl Serialize for Range {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Range {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Range, D::Error> {
        let s = String::deserialize(d)?;
        Range::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// How the layer got onto the device: in the image, or pushed later as a named patch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Via {
    Image,
    Patch { name: String },
}

/// The record a layer replaced (so a rollback knows where to go).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PreviousRecord {
    pub version: String,
    pub commit: String,
    pub sha256: String,
}

/// One layer's record. Unknown fields are kept in `extra` and written back.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LayerRecord {
    pub layer: String,
    pub version: String,
    /// The short commit the layer was built from.
    pub commit: String,
    pub commit_full: String,
    pub tree_clean: bool,
    /// The cargo profile (release, device, ...).
    pub profile: String,
    /// The target triple.
    pub target: String,
    /// Build time, unix seconds.
    pub built: u64,
    /// A class of build host (never a machine name or a person's name).
    pub host_class: String,
    pub sha256: String,
    #[serde(default)]
    pub provides: BTreeMap<String, Ver>,
    #[serde(default)]
    pub requires: BTreeMap<String, Range>,
    pub via: Via,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<PreviousRecord>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// The whole `layers.json`: the schema number, the records, and any unknown top-level fields.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LayerFile {
    pub schema: u32,
    pub layers: Vec<LayerRecord>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Read a `layers.json`. Refuses a schema above [`SCHEMA`] by name, and a file with no schema number.
pub fn parse(text: &str) -> Result<LayerFile, String> {
    let raw: Value = serde_json::from_str(text).map_err(|e| format!("layers.json is not JSON: {e}"))?;
    let schema = raw
        .get("schema")
        .and_then(Value::as_u64)
        .ok_or_else(|| "layers.json has no schema number, so it is not used".to_string())?;
    if schema > SCHEMA as u64 {
        return Err(format!("layers.json is schema {schema}, newer than the schema {SCHEMA} this device reads, so it is not used"));
    }
    serde_json::from_value(raw).map_err(|e| format!("layers.json cannot be read: {e}"))
}

/// Write a `layers.json`: stable key order, a trailing newline, the same bytes for the same record.
pub fn write(file: &LayerFile) -> String {
    let mut s = serde_json::to_string_pretty(file).expect("a layer file always serializes");
    s.push('\n');
    s
}

fn join_names(names: &[&str]) -> String {
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => last.to_string(),
        Some((last, init)) => format!("{} and {last}", init.join(", ")),
    }
}

/// Mismatches in words: layers built from different commits or profiles, and a `requires` no other layer's `provides` meets.
/// An empty list means the set fits.
pub fn mismatches(file: &LayerFile) -> Vec<String> {
    let mut out: Vec<String> = tree_profile_mismatch(file).into_iter().collect();
    out.extend(requires_mismatches(file));
    out
}

/// One sentence when the layers were built from different commits or with different profiles (the smallest group first), else `None`.
pub fn tree_profile_mismatch(file: &LayerFile) -> Option<String> {
    // groups of layers by (commit, profile), in first-appearance order; the smallest group (the one that differs) is named first
    let mut groups: Vec<(&str, &str, Vec<&LayerRecord>)> = Vec::new();
    for l in &file.layers {
        match groups.iter_mut().find(|g| g.0 == l.commit_full && g.1 == l.profile) {
            Some(g) => g.2.push(l),
            None => groups.push((l.commit_full.as_str(), l.profile.as_str(), vec![l])),
        }
    }
    if groups.len() <= 1 {
        return None;
    }
    groups.sort_by_key(|g| g.2.len());
    let clauses: Vec<String> = groups
        .iter()
        .map(|(_, profile, ls)| {
            let names = join_names(&ls.iter().map(|l| l.layer.as_str()).collect::<Vec<_>>());
            let commit = &ls[0].commit;
            if ls.len() == 1 {
                format!("{names} is built from commit {commit} with profile {profile}")
            } else {
                format!("{names} from commit {commit} with profile {profile}")
            }
        })
        .collect();
    Some(clauses.join("; "))
}

/// A `requires` that no other layer's `provides` meets: who asked, for what, and who provides it instead (if anyone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequiresConflict {
    pub layer: String,
    pub interface: String,
    pub range: Range,
    /// The layer that provides the interface with a number outside the range, or `None` when nobody provides it.
    pub provider: Option<(String, Ver)>,
}

impl RequiresConflict {
    pub fn sentence(&self) -> String {
        match &self.provider {
            None => format!("{} requires {} {} but nothing provides {}", self.layer, self.interface, self.range, self.interface),
            Some((p, v)) => format!("{} requires {} {} but {p} provides {v}", self.layer, self.interface, self.range),
        }
    }
}

/// Every `requires` that no other layer's `provides` meets.
pub fn requires_conflicts(file: &LayerFile) -> Vec<RequiresConflict> {
    let mut out = Vec::new();
    for l in &file.layers {
        for (iface, range) in &l.requires {
            let providers: Vec<&LayerRecord> = file.layers.iter().filter(|p| p.layer != l.layer && p.provides.contains_key(iface)).collect();
            match providers.first() {
                None => out.push(RequiresConflict { layer: l.layer.clone(), interface: iface.clone(), range: range.clone(), provider: None }),
                Some(_) if providers.iter().any(|p| range.contains(&p.provides[iface])) => {}
                Some(p) => out.push(RequiresConflict { layer: l.layer.clone(), interface: iface.clone(), range: range.clone(), provider: Some((p.layer.clone(), p.provides[iface].clone())) }),
            }
        }
    }
    out
}

/// One sentence per `requires` that no other layer's `provides` meets.
pub fn requires_mismatches(file: &LayerFile) -> Vec<String> {
    requires_conflicts(file).iter().map(RequiresConflict::sentence).collect()
}

fn age(secs: u64) -> String {
    if secs < 3600 {
        format!("{} min", secs / 60)
    } else if secs < 86400 {
        format!("{} h", secs / 3600)
    } else {
        format!("{} d", secs / 86400)
    }
}

/// One line per layer for `dev info --layers`: layer, version, short commit, profile, age at `now` (unix seconds), via.
pub fn describe(file: &LayerFile, now: u64) -> Vec<String> {
    file.layers
        .iter()
        .map(|l| {
            let via = match &l.via {
                Via::Image => "image".to_string(),
                Via::Patch { name } => format!("patch {name}"),
            };
            let dirty = if l.tree_clean { "" } else { " (tree dirty)" };
            format!("{} {} {} {} age {} via {via}{dirty}", l.layer, l.version, l.commit, l.profile, age(now.saturating_sub(l.built)))
        })
        .collect()
}

#[cfg(test)]
#[path = "layerrecord_tests.rs"]
mod tests;
