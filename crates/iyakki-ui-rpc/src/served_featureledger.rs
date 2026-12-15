//! The feature ledger over the UI socket (F-IDE-72, decision D-1202-1): the Features screen of the AI IDE in the UI program asks the core for the
//! person's own ledger. Served as one object, `CoreFeatureLedger`, made by the root call `core_feature_ledger`.
//! WHAT: this whole file. WHY: the ledger is the core's; the screen has no folder and no git. HOW TO REMOVE: delete the file, its `mod`/`pub use` lines
//! in lib.rs, the `feature_ledger` field of `ServedParts` (served.rs) and its line in `served_person.rs` and `iyakki-compose/src/rpc.rs`.
//!
//! The rules, kept in this one file (the screen's own checks are not trusted):
//! * Who: every call acts for the account signed in on the connection; nobody signed in is refused in words. The screen sends no account name.
//! * Whose: the facet is handed the account of the connection, and so reads and writes only that account's own ledger.
//! * Changes ask first: a change comes with `confirmed`; without it the core answers the question (`iyakki_agent_api::question`) and the facet is NOT called.
//!   With it the change is made and written to the audit log as `features.<decide|note|park|resume|leave>` with the account and the outcome in
//!   words; the typed text, the reason and the feature's words are never in the audit line.
//! * Sizes: a feature id at most 128 characters, typed text at most 4000, at most 64 ids to resume; anything over is refused.

use std::sync::Arc;

use iyakki_agent_api::{FeatureLedger, LedgerAutoResume, LedgerCard, LedgerChange, LedgerDetail, LedgerGroup, LedgerReply, LedgerRow};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreFeatureLedger";
const MAX_ID: usize = 128;
const MAX_TEXT: usize = 4000;
const MAX_IDS: usize = 64;

/// The core's end: the real ledger as the root object `CoreFeatureLedger`, made by the root call `core_feature_ledger`.
pub(crate) fn serve_feature_ledger_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_feature_ledger" => ServedParts::need(&root.parts.feature_ledger, "feature ledger").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(LedgerObj { facet }))))),
        _ => return None,
    })
}

/// A row as it crosses: (id, title, branch, merge, agent, state, orphan, start, end).
type RowW = (String, String, String, String, String, String, bool, Option<u64>, Option<u64>);
/// A card line as it crosses: (feature, title, agent, cause, how).
type CardW = (String, String, String, String, String);

fn row_enc(r: LedgerRow) -> RowW {
    (r.id, r.title, r.branch, r.merge, r.agent, r.state, r.orphan, r.start, r.end)
}

fn row_dec(w: RowW) -> LedgerRow {
    LedgerRow { id: w.0, title: w.1, branch: w.2, merge: w.3, agent: w.4, state: w.5, orphan: w.6, start: w.7, end: w.8 }
}

fn card_enc(c: LedgerCard) -> CardW {
    (c.feature, c.title, c.agent, c.cause, c.how)
}

fn card_dec(w: CardW) -> LedgerCard {
    LedgerCard { feature: w.0, title: w.1, agent: w.2, cause: w.3, how: w.4 }
}

fn change_of(word: &str) -> Result<LedgerChange, String> {
    Ok(match word {
        "decide" => LedgerChange::Decide,
        "note" => LedgerChange::Note,
        "park" => LedgerChange::Park,
        "resume" => LedgerChange::Resume,
        "leave" => LedgerChange::Leave,
        other => return Err(format!("{IFACE} has no change {other}")),
    })
}

/// The size limits of a change, in words (checked before anything reaches the facet).
fn check_sizes(feature: &str, what: &str, why: &str, ids: &[String]) -> Result<(), String> {
    if feature.len() > MAX_ID || ids.iter().any(|i| i.len() > MAX_ID) {
        return Err("a feature id is at most 128 characters".into());
    }
    if what.chars().count() > MAX_TEXT || why.chars().count() > MAX_TEXT {
        return Err(format!("the text is too long (at most {MAX_TEXT} characters)"));
    }
    if ids.len() > MAX_IDS {
        return Err(format!("at most {MAX_IDS} features at once"));
    }
    Ok(())
}

struct LedgerObj {
    facet: Arc<dyn FeatureLedger>,
}

impl Served for LedgerObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "rows" => {
                let me = acting(reg)?;
                let r: Result<Vec<RowW>, String> = self.facet.rows(&me).map(|v| v.into_iter().map(row_enc).collect());
                ser(&r)
            }
            "card" => {
                let me = acting(reg)?;
                let r: Result<Vec<CardW>, String> = self.facet.card(&me).map(|v| v.into_iter().map(card_enc).collect());
                ser(&r)
            }
            // F-IDE-83: the card after sign-in; the core marks what the restart interrupted, for the account of the connection only
            "restart_card" => {
                let me = acting(reg)?;
                let r: Result<Vec<CardW>, String> = self.facet.restart_card(&me).map(|v| v.into_iter().map(card_enc).collect());
                ser(&r)
            }
            "change" => {
                let me = acting(reg)?;
                let (word, feature, what, why, ids, confirmed): (String, String, String, String, Vec<String>, bool) = de(a)?;
                let change = change_of(&word)?;
                if let Err(e) = check_sizes(&feature, &what, &why, &ids) {
                    return ser(&Err::<(bool, String), String>(e));
                }
                // without the yes the answer is the question in the core's own words and the facet is NOT called: a facet that forgot to ask
                // can still change nothing through the screen
                if !confirmed {
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::question(change, &feature, &ids))));
                }
                let r = self.facet.change(&me, change, &feature, &what, &why, &ids, true);
                if let Some(f) = reg.side().audit {
                    f(&format!("features.{}", change.word()), &format!("{me} via the UI program: {}", if r.is_ok() { "done" } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            // F-IDE-85: one feature's whole story and its laid-out graph; the account of the connection only
            "detail" => {
                let me = acting(reg)?;
                let (feature,): (String,) = de(a)?;
                if feature.len() > MAX_ID {
                    return ser(&Err::<LedgerDetail, String>("a feature id is at most 128 characters".into()));
                }
                ser(&self.facet.detail(&me, &feature))
            }
            // F-IDE-86: merge and import ask first like every change; without the yes the answer is the question and the facet is NOT called.
            // Only the feature id comes from the screen (never a branch name or a command).
            "merge" => {
                let me = acting(reg)?;
                let (feature, confirmed): (String, bool) = de(a)?;
                if feature.len() > MAX_ID {
                    return ser(&Err::<(bool, String), String>("a feature id is at most 128 characters".into()));
                }
                if !confirmed {
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::merge_question(&feature))));
                }
                let r = self.facet.merge(&me, &feature, true);
                if let Some(f) = reg.side().audit {
                    f("features.merge", &format!("{me} via the UI program: {}", if r.is_ok() { "done" } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            "import" => {
                let me = acting(reg)?;
                let (confirmed,): (bool,) = de(a)?;
                if !confirmed {
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::import_question())));
                }
                let r = self.facet.import(&me, true);
                if let Some(f) = reg.side().audit {
                    f("features.import", &format!("{me} via the UI program: {}", if r.is_ok() { "done" } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            // F-SDK-7411: the feature map of the workspace the person's AI IDE opened. Read-only, no argument: the screen names no path.
            "groups" => {
                let me = acting(reg)?;
                ser(&self.facet.groups(&me))
            }
            // F-IDE-80: the person's automatic-resume setting; a change asks first like every other
            "auto_resume" => {
                let me = acting(reg)?;
                ser(&self.facet.auto_resume(&me))
            }
            "set_auto_resume" => {
                let me = acting(reg)?;
                let (on, agents, confirmed): (bool, Vec<String>, bool) = de(a)?;
                if agents.len() > MAX_IDS || agents.iter().any(|x| x.len() > MAX_ID) {
                    return ser(&Err::<(bool, String), String>("too many agents or a name that is too long".into()));
                }
                if !confirmed {
                    // an "on" with nobody named is refused before it is asked (the facet's own rule, kept here too)
                    if on && agents.is_empty() {
                        return ser(&Err::<(bool, String), String>("name at least one agent that may resume by itself, or leave this off".into()));
                    }
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::auto_resume_question(on, &agents))));
                }
                let r = self.facet.set_auto_resume(&me, on, &agents, true);
                if let Some(f) = reg.side().audit {
                    f("features.auto_resume", &format!("{me} via the UI program: {}", if r.is_ok() { if on { "on" } else { "off" } } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The ledger as the program has it: asks the core for everything; the screen sends no account name.
pub struct RemoteFeatureLedger {
    rpc: Rpc,
    obj: u64,
}

impl RemoteFeatureLedger {
    /// Ask the core for its ledger object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteFeatureLedger>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_feature_ledger", json!([]))?;
        Ok(Arc::new(RemoteFeatureLedger { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl FeatureLedger for RemoteFeatureLedger {
    fn rows(&self, _user: &str) -> Result<Vec<LedgerRow>, String> {
        Ok(self.ask::<Result<Vec<RowW>, String>>("rows", json!([]))??.into_iter().map(row_dec).collect())
    }
    fn card(&self, _user: &str) -> Result<Vec<LedgerCard>, String> {
        Ok(self.ask::<Result<Vec<CardW>, String>>("card", json!([]))??.into_iter().map(card_dec).collect())
    }
    fn restart_card(&self, _user: &str) -> Result<Vec<LedgerCard>, String> {
        Ok(self.ask::<Result<Vec<CardW>, String>>("restart_card", json!([]))??.into_iter().map(card_dec).collect())
    }
    fn change(&self, _user: &str, change: LedgerChange, feature: &str, what: &str, why: &str, ids: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("change", json!([change.word(), feature, what, why, ids, confirmed]))??;
        Ok(LedgerReply { done, text })
    }
    fn detail(&self, _user: &str, feature: &str) -> Result<LedgerDetail, String> {
        self.ask::<Result<LedgerDetail, String>>("detail", json!([feature]))?
    }
    fn merge(&self, _user: &str, feature: &str, confirmed: bool) -> Result<LedgerReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("merge", json!([feature, confirmed]))??;
        Ok(LedgerReply { done, text })
    }
    fn import(&self, _user: &str, confirmed: bool) -> Result<LedgerReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("import", json!([confirmed]))??;
        Ok(LedgerReply { done, text })
    }
    fn groups(&self, _user: &str) -> Result<Vec<LedgerGroup>, String> {
        self.ask::<Result<Vec<LedgerGroup>, String>>("groups", json!([]))?
    }
    fn auto_resume(&self, _user: &str) -> Result<LedgerAutoResume, String> {
        self.ask::<Result<LedgerAutoResume, String>>("auto_resume", json!([]))?
    }
    fn set_auto_resume(&self, _user: &str, on: bool, agents: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("set_auto_resume", json!([on, agents, confirmed]))??;
        Ok(LedgerReply { done, text })
    }
}

/// What the program has when the core gives no ledger: every call refuses with the core's reason.
pub struct RefusingFeatureLedger(pub String);

impl FeatureLedger for RefusingFeatureLedger {
    fn rows(&self, _user: &str) -> Result<Vec<LedgerRow>, String> {
        Err(self.0.clone())
    }
    fn card(&self, _user: &str) -> Result<Vec<LedgerCard>, String> {
        Err(self.0.clone())
    }
    fn restart_card(&self, _user: &str) -> Result<Vec<LedgerCard>, String> {
        Err(self.0.clone())
    }
    fn change(&self, _user: &str, _c: LedgerChange, _f: &str, _w: &str, _y: &str, _i: &[String], _ok: bool) -> Result<LedgerReply, String> {
        Err(self.0.clone())
    }
    fn detail(&self, _user: &str, _f: &str) -> Result<LedgerDetail, String> {
        Err(self.0.clone())
    }
    fn merge(&self, _user: &str, _f: &str, _ok: bool) -> Result<LedgerReply, String> {
        Err(self.0.clone())
    }
    fn import(&self, _user: &str, _ok: bool) -> Result<LedgerReply, String> {
        Err(self.0.clone())
    }
    fn groups(&self, _user: &str) -> Result<Vec<LedgerGroup>, String> {
        Err(self.0.clone())
    }
    fn auto_resume(&self, _user: &str) -> Result<LedgerAutoResume, String> {
        Err(self.0.clone())
    }
    fn set_auto_resume(&self, _user: &str, _on: bool, _a: &[String], _ok: bool) -> Result<LedgerReply, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_change_word_round_trips_and_an_unknown_one_is_refused() {
        for c in [LedgerChange::Decide, LedgerChange::Note, LedgerChange::Park, LedgerChange::Resume, LedgerChange::Leave] {
            assert_eq!(change_of(c.word()).unwrap(), c);
        }
        assert!(change_of("merge").is_err(), "merge is not served here (it runs git, a later row)");
    }

    #[test]
    fn sizes_are_limited_before_anything_reaches_the_facet() {
        assert!(check_sizes("F-A-1", "text", "why", &[]).is_ok());
        assert!(check_sizes(&"x".repeat(MAX_ID + 1), "", "", &[]).is_err());
        assert!(check_sizes("F-A-1", &"x".repeat(MAX_TEXT + 1), "", &[]).is_err());
        assert!(check_sizes("", "", "", &vec!["F-A-1".to_string(); MAX_IDS + 1]).is_err());
    }

    #[test]
    fn a_row_and_a_card_line_cross_whole() {
        let r = LedgerRow { id: "F-1".into(), title: "t".into(), branch: "b".into(), merge: "open".into(), agent: "a".into(), state: "running".into(), orphan: true, start: Some(1), end: None };
        assert_eq!(row_dec(row_enc(r.clone())), r);
        let c = LedgerCard { feature: "F-1".into(), title: "t".into(), agent: "a".into(), cause: "reboot".into(), how: "h".into() };
        assert_eq!(card_dec(card_enc(c.clone())), c);
    }

    #[test]
    fn a_core_without_a_ledger_refuses_every_call_with_its_reason() {
        let r = RefusingFeatureLedger("no ledger here".into());
        assert_eq!(r.rows("ann").unwrap_err(), "no ledger here");
        assert_eq!(r.card("ann").unwrap_err(), "no ledger here");
        assert_eq!(r.groups("ann").unwrap_err(), "no ledger here");
        assert_eq!(r.change("ann", LedgerChange::Note, "F-1", "x", "", &[], true).unwrap_err(), "no ledger here");
    }
}
