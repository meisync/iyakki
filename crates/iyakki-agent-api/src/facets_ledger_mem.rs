//! The fake core's feature ledger (F-IDE-87): an in-memory [`FeatureLedger`] with one ledger per account, for tests, the SAMPLE pane and a
//! preview with no core.
//!
//! WHAT: [`MemFeatureLedger`]. WHY: the Features screen's adapter (`CoreFeaturesPort` in iyakki-apps) and the chat tools need a ledger that
//! keeps the rules a screen can see, without a data folder. HOW: it follows the real one (`iyakki_agent::featuresledger_facet`): a change
//! without the yes is only the question, a park needs a reason and a feature of the account's OWN ledger, one account never sees another's
//! rows. HOW TO REMOVE: delete this file and its two lines in lib.rs.

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::facets_ledger::{auto_resume_question, import_question, LedgerAutoResume, merge_question, question, FeatureLedger, LedgerCard, LedgerChange, LedgerDetail, LedgerGroup, LedgerReply, LedgerRow, NO_FEATURE_FILE};

#[derive(Default)]
pub struct MemFeatureLedger {
    rows: Mutex<BTreeMap<String, Vec<LedgerRow>>>,
    cards: Mutex<BTreeMap<String, Vec<LedgerCard>>>,
    /// The stories (F-IDE-85) by account then feature id; a feature with no story gets one made from its row.
    stories: Mutex<BTreeMap<(String, String), LedgerDetail>>,
    /// The automatic-resume setting by account (F-IDE-80).
    auto: Mutex<BTreeMap<String, LedgerAutoResume>>,
    /// The feature map by account (F-SDK-7411); an account with none has no feature file.
    groups: Mutex<BTreeMap<String, Vec<LedgerGroup>>>,
}

impl MemFeatureLedger {
    pub fn new() -> MemFeatureLedger {
        MemFeatureLedger::default()
    }
    /// Give `user` a feature map (what a workspace's FEATURES.md would have grouped).
    pub fn put_groups(&self, user: &str, groups: Vec<LedgerGroup>) {
        self.groups.lock().unwrap().insert(user.to_string(), groups);
    }
    /// Add (or replace, by id) a feature in `user`'s ledger.
    pub fn put(&self, user: &str, row: LedgerRow) {
        let mut g = self.rows.lock().unwrap();
        let v = g.entry(user.to_string()).or_default();
        v.retain(|r| r.id != row.id);
        v.push(row);
    }
    /// Set the interrupted features of `user`'s resume card.
    pub fn set_card(&self, user: &str, card: Vec<LedgerCard>) {
        self.cards.lock().unwrap().insert(user.to_string(), card);
    }
}

impl MemFeatureLedger {
    /// Give a feature a whole story (summary, decisions, graph) for `user`; the row must be `put` as well.
    pub fn put_detail(&self, user: &str, d: LedgerDetail) {
        self.stories.lock().unwrap().insert((user.to_string(), d.id.clone()), d);
    }
}

impl FeatureLedger for MemFeatureLedger {
    fn rows(&self, user: &str) -> Result<Vec<LedgerRow>, String> {
        let mut v = self.rows.lock().unwrap().get(user).cloned().unwrap_or_default();
        v.sort_by(|a, b| b.orphan.cmp(&a.orphan).then_with(|| a.id.cmp(&b.id)));
        Ok(v)
    }

    fn card(&self, user: &str) -> Result<Vec<LedgerCard>, String> {
        Ok(self.cards.lock().unwrap().get(user).cloned().unwrap_or_default())
    }

    fn restart_card(&self, user: &str) -> Result<Vec<LedgerCard>, String> {
        self.card(user)
    }

    fn change(&self, user: &str, change: LedgerChange, feature: &str, what: &str, _why: &str, ids: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        // the checks come first, so a question is never asked about a change that would be refused (as the real ledger does)
        if matches!(change, LedgerChange::Decide | LedgerChange::Note | LedgerChange::Park) {
            let known = self.rows.lock().unwrap().get(user).is_some_and(|v| v.iter().any(|r| r.id == feature));
            if !known {
                return Err(format!("{feature} is not in the ledger"));
            }
        }
        if change == LedgerChange::Park && what.trim().is_empty() {
            return Err("say why it is parked".into());
        }
        if !confirmed {
            return Ok(LedgerReply { done: false, text: question(change, feature, ids) });
        }
        match change {
            LedgerChange::Park => {
                if let Some(r) = self.rows.lock().unwrap().get_mut(user).and_then(|v| v.iter_mut().find(|r| r.id == feature)) {
                    r.merge = format!("parked: {}", what.trim());
                }
                Ok(LedgerReply { done: true, text: format!("Parked {feature}.") })
            }
            LedgerChange::Resume | LedgerChange::Leave => {
                let mut cards = self.cards.lock().unwrap();
                let card = cards.entry(user.to_string()).or_default();
                let all = change == LedgerChange::Leave || ids.is_empty();
                let n = if all { card.len() } else { card.iter().filter(|c| ids.contains(&c.feature)).count() };
                if all {
                    card.clear();
                } else {
                    card.retain(|c| !ids.contains(&c.feature));
                }
                Ok(LedgerReply { done: true, text: if change == LedgerChange::Leave { format!("Left {n} stopped.") } else { format!("Queued {n} to resume.") } })
            }
            LedgerChange::Decide | LedgerChange::Note => Ok(LedgerReply { done: true, text: format!("Recorded on {feature}.") }),
        }
    }
    fn detail(&self, user: &str, feature: &str) -> Result<LedgerDetail, String> {
        let row = self.rows.lock().unwrap().get(user).and_then(|v| v.iter().find(|r| r.id == feature).cloned()).ok_or_else(|| format!("{feature} is not in the ledger"))?;
        if let Some(d) = self.stories.lock().unwrap().get(&(user.to_string(), feature.to_string())) {
            // the row is the truth for the merge word: a park made after the story was stored shows
            return Ok(LedgerDetail { merge: row.merge.clone(), ..d.clone() });
        }
        Ok(LedgerDetail { id: row.id, title: row.title, branch: row.branch, merge: row.merge, agent: row.agent, state: row.state, orphan: row.orphan, start: row.start, end: row.end, ..Default::default() })
    }

    fn merge(&self, user: &str, feature: &str, confirmed: bool) -> Result<LedgerReply, String> {
        let mut g = self.rows.lock().unwrap();
        let r = g.get_mut(user).and_then(|v| v.iter_mut().find(|r| r.id == feature)).ok_or_else(|| format!("{feature} is not in the ledger"))?;
        if r.merge.starts_with("merged") {
            return Err(format!("{feature} is merged already"));
        }
        if !confirmed {
            return Ok(LedgerReply { done: false, text: merge_question(feature) });
        }
        r.merge = "merged (merge)".into();
        Ok(LedgerReply { done: true, text: format!("Merged {feature}.") })
    }

    fn groups(&self, user: &str) -> Result<Vec<LedgerGroup>, String> {
        self.groups.lock().unwrap().get(user).cloned().ok_or_else(|| NO_FEATURE_FILE.to_string())
    }

    fn auto_resume(&self, user: &str) -> Result<LedgerAutoResume, String> {
        Ok(self.auto.lock().unwrap().get(user).cloned().unwrap_or_default())
    }

    fn set_auto_resume(&self, user: &str, on: bool, agents: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        // the same refusal as the real setting: "on" with nobody named only looks like a promise
        if on && agents.is_empty() {
            return Err("name at least one agent that may resume by itself, or leave this off".into());
        }
        if !confirmed {
            return Ok(LedgerReply { done: false, text: auto_resume_question(on, agents) });
        }
        self.auto.lock().unwrap().insert(user.to_string(), LedgerAutoResume { enabled: on, agents: if on { agents.to_vec() } else { Vec::new() } });
        Ok(LedgerReply { done: true, text: if on { "Automatic resume is on.".into() } else { "Automatic resume is off.".into() } })
    }

    fn import(&self, _user: &str, confirmed: bool) -> Result<LedgerReply, String> {
        if !confirmed {
            return Ok(LedgerReply { done: false, text: import_question() });
        }
        Ok(LedgerReply { done: true, text: "Imported: nothing new.".into() })
    }
}
