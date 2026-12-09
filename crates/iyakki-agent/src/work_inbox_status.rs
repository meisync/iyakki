//! What the core says about the AI IDE's tile on the home screen (F-IDE-136): how many of the person's agent runs wait for them (an approval card, in any
//! workspace), as the corner badge, the line under the tile's name and a row of the Attention list. The Home chip counts the same rows.
//!
//! RULES: names and numbers only; the person's own ledger only; a person who never had a ledger has none made by asking (the folder is looked at first).
//! HOW TO REMOVE: delete this file, its `mod` line in lib.rs and the one call in `corehandle.rs` (`AppStatuses::all`).

use std::path::Path;

use iyakki_core_api::{AppStatus, StatusKind};
use iyakki_work_model::ItemState;

/// The tile's status for this person: `None` when no run waits.
pub fn ide_status(data: &Path, user: &str) -> Option<AppStatus> {
    let dir = crate::work_ledger::person_dir(data, user).ok()?;
    if !dir.join("work.ledger").exists() {
        return None;
    }
    let n = crate::work_ledger::for_user(data, user).ok()?.items(None, 200).iter().filter(|r| r.state == ItemState::NeedsApproval).count();
    (n > 0).then(|| {
        let line = format!("{n} agent {} waiting for you", if n == 1 { "run" } else { "runs" });
        AppStatus { kind: StatusKind::Attention, line: line.clone(), count: n, needs: Some(("Agent runs".into(), format!("{line} in the AI IDE"))) }
    })
}
