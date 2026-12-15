//! The reader behind a `work` ticket of the pending-work ledger (F-AI-18): one item of a person's own work ledger, seen as how it stands.
//!
//! WHAT: [`reader`] turns a [`WorkLedger`] into the [`WorkReader`] a [`crate::pending::Feed`] carries. It only reads (`WorkLedger::status`), so
//! it needs no approval, and it is made from the ledger of the person the chat belongs to, so one person's wait never sees another's items.
//! HOW TO REMOVE: delete this file, its test file, `Source::Work` and `Feed::work` in `pending.rs` and the `work_id` branch of `wait_for`.

use std::sync::Arc;

use iyakki_work_model::ItemState;

use crate::pending::{WorkEnd, WorkReader};
use crate::work_ledger::WorkLedger;

/// How `id` stands in `w`: waiting, running, paused and blocked items are not over; an item the ledger does not know is gone.
pub fn reader(w: Arc<WorkLedger>) -> WorkReader {
    Arc::new(move |id: &str| match w.status(id) {
        Err(_) => WorkEnd::Gone,
        Ok(s) => {
            // the words of an end that went wrong are the reason; the last progress line is what a good end said
            let why = WorkLedger::words_of(&s.reason);
            let said = |fallback: &str| if !why.is_empty() { why.clone() } else if !s.last_text.is_empty() { s.last_text.clone() } else { fallback.to_string() };
            match s.state {
                ItemState::NeedsApproval => WorkEnd::Needs(s.card.as_ref().map(|c| c.summary.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| said("the item waits for you"))),
                ItemState::Queued | ItemState::Leased | ItemState::Running | ItemState::Blocked => WorkEnd::Running,
                ItemState::Succeeded => WorkEnd::Ok(if s.last_text.is_empty() { "the item finished".into() } else { s.last_text.clone() }),
                ItemState::Failed => WorkEnd::Failed(said("the item failed")),
                ItemState::Cancelled => WorkEnd::Stopped(said("the item was cancelled")),
                ItemState::Expired => WorkEnd::Failed("the item's deadline passed".into()),
                ItemState::Poisoned => WorkEnd::Failed("the item took its hosts down too often and waits for a person".into()),
            }
        }
    })
}
