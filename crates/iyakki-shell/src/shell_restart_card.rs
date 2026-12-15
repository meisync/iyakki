//! The restart card after sign-in (F-IDE-83). The AI IDE shows the resume card when it opens (F-IDE-63); a person who signs in after a restart and does
//! not open the AI IDE would never hear that their agents were cut off. So at sign-in the shell asks the core (`FeatureLedger::restart_card`: the core marks
//! what ran under an older boot as interrupted, with the cause it read from its own log and the update marker) and leaves ONE inbox line that opens the AI IDE.
//! The shell holds no ledger and no folder: it only words what the core gave. Nothing is started and nothing is resumed here (that is the card's Resume
//! button in the AI IDE, which asks first). A core without a ledger says nothing (the AI IDE says it when opened).
//!
//! HOW TO REMOVE: delete this file and its test file, their two `mod` lines in shell.rs and the one call in `sign_in`.

use super::*;
use iyakki_agent_api::LedgerCard;

/// How many titles the line names before "and N more".
const NAMED: usize = 3;

/// The title and the body of the inbox line, or `None` when nothing was interrupted.
pub(super) fn restart_notice(cards: &[LedgerCard]) -> Option<(String, String)> {
    let first = cards.first()?;
    let cause = if first.cause.is_empty() { "the restart" } else { first.cause.as_str() };
    let n = cards.len();
    let title = format!("{n} {} interrupted by {cause}", if n == 1 { "piece of work was" } else { "pieces of work were" });
    let titles: Vec<&str> = cards.iter().take(NAMED).map(|c| if c.title.is_empty() { c.feature.as_str() } else { c.title.as_str() }).collect();
    let more = if n > NAMED { format!(" and {} more", n - NAMED) } else { String::new() };
    Some((title, format!("{}{more}. Open the AI IDE to resume it or leave it stopped; nothing starts by itself.", titles.join(", "))))
}

impl Shell {
    /// At sign-in: one inbox line for the work the restart interrupted (see the file's note).
    pub(super) fn restart_card_notice(&mut self, user: &str) {
        let ledger = iyakki_apps::agent().host_probe().feature_ledger(self.env.data_dir());
        match ledger.restart_card(user) {
            Ok(cards) => {
                if let Some((title, body)) = restart_notice(&cards) {
                    // once for this restart: the same line is not added again by a second sign-in of the same boot
                    let _ = self.env.notify_once(user, iyakki_shared::inbox::Kind::Warning, &title, &body, Some(iyakki_shared::inbox::Link::new("ide", "")));
                }
            }
            // a core with no ledger is not news at sign-in; any other refusal is written to the audit log in words
            Err(e) if e == iyakki_agent_api::LEDGER_UNAVAILABLE => {}
            Err(e) => self.env.audit.record(user, "features.restart_card.failed", &e),
        }
    }
}
