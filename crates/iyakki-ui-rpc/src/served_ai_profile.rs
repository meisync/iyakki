//! The AI hardware profile of this machine over the UI socket (KI-1097 `ai_profile`): which local models the machine can run. The model picker, the
//! story page and the model settings read it. The object is `CoreAiProfile`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * The machine is the core's. The folder the screen passes to `machine` is dropped: the core counts the Mac model hosts in its own data folder.
//! * Nobody signed in is refused in words; the program shows the reason as the summary line, never an empty page.
//! * The wire carries words, yes/no values and lists only: no Option. A profile crosses as one snapshot (`Snap`); what the profile says about one
//!   install item is one more call (an item id and a yes/no, answered as a kind word and a reason).
//! * Reading is not audited. Nothing here changes the machine.
//! * The page asks on every drawn frame, so the program keeps a snapshot for five seconds instead of calling the core each time.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{AiMachine, AiProfileFacet, ServicesHandle};
use iyakki_shared::aiprofile::Vis;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreAiProfile";
const KEEP: Duration = Duration::from_secs(5);
/// The longest item id the core looks up (the ids of the install items are short words).
const MAX_ITEM: usize = 64;

/// One profile as the wire has it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Snap {
    summary: String,
    capable: bool,
    unknown: bool,
    fits_line: String,
    tier_words: String,
    /// (item id, reason) of the tools hidden on this profile.
    hidden: Vec<(String, String)>,
}

impl Snap {
    fn of(m: &dyn AiMachine) -> Snap {
        Snap { summary: m.summary(), capable: m.capable(), unknown: m.unknown(), fits_line: m.fits_line(), tier_words: m.tier_words(), hidden: m.hidden_items() }
    }
    /// What the program shows when the core cannot answer: the reason in the summary, nothing is claimed about the hardware.
    fn lost(why: &str) -> Snap {
        Snap { summary: why.to_string(), unknown: true, ..Snap::default() }
    }
}

fn enc_vis(v: &Vis) -> (String, String) {
    match v {
        Vis::Show => ("show".into(), String::new()),
        Vis::ShownBecause(r) => ("shown_because".into(), r.clone()),
        Vis::Recommended(r) => ("recommended".into(), r.clone()),
        Vis::NotRecommended(r) => ("not_recommended".into(), r.clone()),
        Vis::Hidden(r) => ("hidden".into(), r.clone()),
    }
}

fn dec_vis(kind: &str, reason: String) -> Vis {
    match kind {
        "shown_because" => Vis::ShownBecause(reason),
        "recommended" => Vis::Recommended(reason),
        "not_recommended" => Vis::NotRecommended(reason),
        "hidden" => Vis::Hidden(reason),
        _ => Vis::Show,
    }
}

/// The core's end: the real facet as the root object `CoreAiProfile`.
pub(crate) fn serve_ai_profile_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_ai_profile" => ServedParts::need(&root.parts.ai_profile, "AI hardware profile").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(AiObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

struct AiObj {
    facet: Arc<dyn AiProfileFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for AiObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "machine" => {
                acting(reg)?;
                ser(&Snap::of(self.facet.machine(self.svc.dir()).as_ref()))
            }
            "this_machine" => {
                acting(reg)?;
                ser(&Snap::of(self.facet.this_machine().as_ref()))
            }
            "local_capable" => {
                acting(reg)?;
                ser(&self.facet.local_capable())
            }
            "visibility" => {
                let (item, show_all): (String, bool) = de(a)?;
                acting(reg)?;
                if item.is_empty() || item.len() > MAX_ITEM || !item.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') {
                    return Err("That is not the id of an install item.".into());
                }
                ser(&enc_vis(&self.facet.this_machine().visibility(&item, show_all)))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// A profile as the program holds it: the snapshot, and what the core said about single items (asked once each, kept as long as the snapshot).
struct RemoteMachine {
    rpc: Rpc,
    obj: u64,
    snap: Snap,
    vis: Mutex<HashMap<(String, bool), Vis>>,
}

impl std::fmt::Debug for RemoteMachine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteMachine").field("snap", &self.snap).finish()
    }
}

impl AiMachine for RemoteMachine {
    fn summary(&self) -> String {
        self.snap.summary.clone()
    }
    fn capable(&self) -> bool {
        self.snap.capable
    }
    fn unknown(&self) -> bool {
        self.snap.unknown
    }
    fn fits_line(&self) -> String {
        self.snap.fits_line.clone()
    }
    fn tier_words(&self) -> String {
        self.snap.tier_words.clone()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        self.snap.hidden.clone()
    }
    fn visibility(&self, item_id: &str, show_all: bool) -> Vis {
        let key = (item_id.to_string(), show_all);
        let mut seen = self.vis.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = seen.get(&key) {
            return v.clone();
        }
        // a core that cannot answer says nothing about the item: it is shown
        let v = match self.rpc.call::<(String, String)>(IFACE, self.obj, "visibility", json!([item_id, show_all])) {
            Ok((kind, reason)) => dec_vis(&kind, reason),
            Err(_) => Vis::Show,
        };
        seen.insert(key, v.clone());
        v
    }
}

type Slot = Mutex<Option<(Instant, Arc<dyn AiMachine>)>>;

/// The profile as the program has it: asked from the core, kept for five seconds.
pub struct RemoteAiProfile {
    rpc: Rpc,
    obj: u64,
    machine: Slot,
    this: Slot,
    capable: Mutex<Option<(Instant, bool)>>,
}

impl RemoteAiProfile {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteAiProfile>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_ai_profile", json!([]))?;
        Ok(Arc::new(RemoteAiProfile { rpc: rpc.clone(), obj, machine: Mutex::new(None), this: Mutex::new(None), capable: Mutex::new(None) }))
    }

    fn kept(&self, slot: &Slot, call: &str) -> Arc<dyn AiMachine> {
        let mut last = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, m)) = &*last {
            if at.elapsed() < KEEP {
                return m.clone();
            }
        }
        let snap = self.rpc.call::<Snap>(IFACE, self.obj, call, json!([])).unwrap_or_else(|why| Snap::lost(&why));
        let m: Arc<dyn AiMachine> = Arc::new(RemoteMachine { rpc: self.rpc.clone(), obj: self.obj, snap, vis: Mutex::new(HashMap::new()) });
        *last = Some((Instant::now(), m.clone()));
        m
    }
}

impl Drop for RemoteAiProfile {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl AiProfileFacet for RemoteAiProfile {
    /// The folder is dropped: the core counts the model hosts in its own data folder.
    fn machine(&self, _data: &Path) -> Arc<dyn AiMachine> {
        self.kept(&self.machine, "machine")
    }
    fn local_capable(&self) -> bool {
        let mut last = self.capable.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, c)) = *last {
            if at.elapsed() < KEEP {
                return c;
            }
        }
        let c = self.rpc.call::<bool>(IFACE, self.obj, "local_capable", json!([])).unwrap_or(false);
        *last = Some((Instant::now(), c));
        c
    }
    fn this_machine(&self) -> Arc<dyn AiMachine> {
        self.kept(&self.this, "this_machine")
    }
}

/// A profile with no connection behind it: the reason as the summary, nothing claimed about the hardware.
#[derive(Debug)]
struct LostMachine(Snap);

impl AiMachine for LostMachine {
    fn summary(&self) -> String {
        self.0.summary.clone()
    }
}

/// What the program has when the core gives no such object: every profile says why in its summary line.
pub struct RefusingAiProfile(pub String);

impl AiProfileFacet for RefusingAiProfile {
    fn machine(&self, _data: &Path) -> Arc<dyn AiMachine> {
        self.this_machine()
    }
    fn this_machine(&self) -> Arc<dyn AiMachine> {
        Arc::new(LostMachine(Snap::lost(&self.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vis_survives_the_wire() {
        for v in [Vis::Show, Vis::ShownBecause("a".into()), Vis::Recommended("b".into()), Vis::NotRecommended("c".into()), Vis::Hidden("d".into())] {
            let (k, r) = enc_vis(&v);
            assert_eq!(dec_vis(&k, r), v);
        }
        assert_eq!(dec_vis("nonsense", "x".into()), Vis::Show);
    }

    #[test]
    fn a_lost_profile_says_why_and_claims_nothing() {
        let m = RefusingAiProfile("not served".into()).this_machine();
        assert_eq!(m.summary(), "not served");
        assert!(m.unknown() && !m.capable());
        assert_eq!(m.visibility("ollama", false), Vis::Show);
        assert!(m.hidden_items().is_empty());
    }

    #[test]
    fn a_snapshot_is_words_and_lists_only() {
        let fake = iyakki_agent_api::FakeAiMachine { summary: "M2, 32 GB".into(), capable: true, fits: "fits: 7B".into(), vis: vec![("ollama".into(), Vis::Hidden("no GPU".into()))], ..Default::default() };
        let v = serde_json::to_value(Snap::of(&fake)).unwrap();
        assert!(v.get("hidden").unwrap().is_array());
        let back: Snap = serde_json::from_value(v).unwrap();
        assert_eq!((back.summary.as_str(), back.capable, back.hidden), ("M2, 32 GB", true, vec![("ollama".to_string(), "no GPU".to_string())]));
    }
}
