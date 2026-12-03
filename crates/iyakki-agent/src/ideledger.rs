//! What the AI IDE does with the feature ledger when it opens (F-IDE-63 import, F-IDE-64 restart detection, F-IDE-65 the resume setting).
//!
//! WHAT: [`boot_id`] reads the machine's boot id; [`cause_of`] words why the machine restarted; [`open_session`] imports the lane ledger and
//! unrecorded branches the FIRST time (a marker file remembers it), then marks every task that was running under an older boot as
//! interrupted; [`import_now`] is the Features screen's Import button; [`load_auto_resume`] / [`save_auto_resume`] keep the person's
//! "Resume interrupted work automatically after a restart" setting (OFF by default, names the agents allowed).
//!
//! WHY: the model functions live in `iyakki_shared::featureledger_auto`; this file is the thin wiring that gives them a real boot id, a real
//! marker and a real settings file, so the tests of the model and of the wiring stay separate.
//!
//! HOW TO REMOVE: delete this file, `ideledger_tests.rs`, their `mod` lines in lib.rs and the calls in `tasks_ledger.rs` / `tasks_facet.rs`.

use std::path::Path;

use iyakki_shared::featureledger::FeatureStore;
use iyakki_shared::featureledger_auto::{self as auto, AutoResume, GitProbe, ImportReport, ResumeCard};

/// The boot id as the kernel gives it; `unknown-boot` when it cannot be read (every start then looks like the same boot, so nothing is
/// ever wrongly marked interrupted).
pub fn read_boot_id(path: &Path) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "unknown-boot".to_string())
}

/// This machine start's boot id, read through the one owner of kernel facts (`iyakki_core_local::kernelfacts`, the kernel_single_reader rule);
/// `unknown-boot` when it cannot be read.
pub fn boot_id() -> String {
    Some(iyakki_core_local::kernelfacts::boot_id()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "unknown-boot".to_string())
}

/// Why the machine restarted, in the words the card shows: an update (a staged update was applied), a crash or power cut (the previous
/// session did not end cleanly, from the core's own log), else a plain reboot.
pub fn cause_of(unclean_previous_session: bool, update_applied: bool) -> &'static str {
    if update_applied {
        "update"
    } else if unclean_previous_session {
        "crash or power cut"
    } else {
        "reboot"
    }
}

/// F-IDE-75: why the machine restarted, from the core's own records instead of a guess. `crash_dir` is the log folder the core keeps its
/// kernel logs in, `update_marker` the file the update flow leaves after it applied an update. An applied update wins (it is the
/// stated reason even after an unclean session); else a note of an unclean end the person has not seen yet means a crash or power
/// cut; else a plain reboot. A note already seen falls back to the plain word (the stricter claim is never made from old news).
///
/// To remove: delete this function and its one call in `tasks_ledger::person_hook`.
pub fn restart_cause(log: &dyn iyakki_core_api::crashlog::CrashLog, crash_dir: &Path, update_marker: &Path) -> &'static str {
    let unclean = log.read_unclean(crash_dir).is_some_and(|u| !u.seen);
    cause_of(unclean, update_marker.exists())
}

/// What opening the AI IDE found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionReport {
    /// True when this was the first open (the import ran).
    pub first_open: bool,
    pub import: Option<ImportReport>,
    /// The features marked interrupted now.
    pub interrupted: Vec<String>,
    /// The card to show (every interrupted feature, also ones marked at an earlier open and not answered yet).
    pub card: ResumeCard,
}

fn sum(a: ImportReport, b: ImportReport) -> ImportReport {
    ImportReport { imported: a.imported + b.imported, already: a.already + b.already, skipped: a.skipped.into_iter().chain(b.skipped).collect() }
}

/// The import of the Import button: the lane ledger text (when the workspace has one) and the branches git knows. Never adds a feature twice.
pub fn import_now(store: &dyn FeatureStore, git: &dyn GitProbe, upstream: &str, lane_text: Option<&str>, now: u64) -> Result<ImportReport, String> {
    let lanes = match lane_text {
        Some(t) => auto::import_lane_ledger(store, t, now)?,
        None => ImportReport::default(),
    };
    // a folder that is not a repository (or git missing) must not stop the lane ledger from being imported: it is said in `skipped`
    let branches = auto::import_branches(store, git, upstream, now).unwrap_or_else(|e| ImportReport { skipped: vec![format!("branches: {e}")], ..ImportReport::default() });
    Ok(sum(lanes, branches))
}

/// The AI IDE opens: import once (the marker), detect the restart, give the card.
#[allow(clippy::too_many_arguments)]
pub fn open_session(store: &dyn FeatureStore, git: &dyn GitProbe, upstream: &str, boot: &str, cause: &str, lane_text: Option<&str>, marker: &Path, now: u64) -> Result<SessionReport, String> {
    let mut r = SessionReport::default();
    if !marker.exists() {
        r.first_open = true;
        r.import = Some(import_now(store, git, upstream, lane_text, now)?);
        if let Some(dir) = marker.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // the marker is written after the import: a failed import is tried again at the next open
        std::fs::write(marker, format!("imported at {now}\n")).map_err(|e| format!("{}: {e}", marker.display()))?;
    }
    r.interrupted = auto::detect_restart(store, boot, Some(cause), now)?;
    r.card = auto::resume_card(store)?;
    Ok(r)
}

/// The settings file's text: `{"enabled":false,"agents":[]}`.
fn setting_json(s: &AutoResume) -> String {
    serde_json::json!({"enabled": s.enabled, "agents": s.agents}).to_string()
}

/// The person's resume setting; OFF with no agent when the file is missing or unreadable (never on by accident).
pub fn load_auto_resume(path: &Path) -> AutoResume {
    let Some(v) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return AutoResume::default() };
    AutoResume { enabled: v.get("enabled").and_then(|e| e.as_bool()) == Some(true), agents: v.get("agents").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default() }
}

/// Keeps the setting. Turning it on without naming an agent is refused: "on" with nobody allowed would only look like a promise.
pub fn save_auto_resume(path: &Path, s: &AutoResume) -> Result<(), String> {
    if s.enabled && s.agents.is_empty() {
        return Err("name at least one agent that may resume by itself, or leave this off".into());
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(path, setting_json(s)).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
#[path = "ideledger_tests.rs"]
mod tests;
