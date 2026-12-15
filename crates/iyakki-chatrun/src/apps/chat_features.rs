//! Chat tools of the Features screen's ledger (F-IDE-89, F-IDE-80): `features_status` (free) reads the person's own feature ledger (how many
//! features, which are interrupted, the automatic-resume setting); `features_set` (asks every time) makes one change: park, note, decide,
//! resume, leave, merge, import or the automatic-resume setting. Both go through the facade getter `host_probe().feature_ledger(..)`, the same
//! facet the Features screen uses, for the signed-in person only, never a path of the agent's own.
//!
//! RULES: the card names the change and the feature and NEVER repeats the typed text (it may hold a secret); the facet refuses text with a
//! credential; a merge sends only the feature id; "on" for the automatic resume must name an agent. Without the person's yes on the card
//! nothing runs (the tool is `Risk::Ask`). The older agent tools `feature_list` and friends (`featuretools.rs`) are for the external agents.
//! HOW TO REMOVE: delete this file, its `pub mod` line in mod.rs and the two lines (entries, prompt rule) in chat_settings.rs.

use super::chat_port::ChatPort;
use super::chat_settings::{no_args, Entry, Env};
use serde_json::{json, Value};

pub const TOOLS: [&str; 2] = ["features_status", "features_set"];

pub const PROMPT_RULE: &str = "\nFEATURE LEDGER: features_status reads the person's own feature ledger (the list, which features were interrupted by a restart and the automatic-resume setting; free). features_set makes ONE change and asks first on a card: action park (feature, text = the reason), note (feature, text), decide (feature, text = what, why), resume (ids, or none for every interrupted feature), leave, merge (feature; the core runs git only after the card is approved), import, or auto_resume (on, agents = the agents that may resume by themselves; on with nobody named is refused). The card never shows what you typed; never put a password or key in text.";

fn s(a: &Value, k: &str) -> String {
    a.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn list(a: &Value, k: &str) -> Vec<String> {
    a.get(k).and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The words of the card: the kind of change and the feature, never the typed text.
fn card(a: &Value) -> String {
    let f = s(a, "feature");
    match s(a, "action").as_str() {
        "park" => format!("Park {f} in your feature ledger, with your reason"),
        "note" => format!("Add a note to {f} in your feature ledger"),
        "decide" => format!("Record a decision on {f} in your feature ledger"),
        "resume" => "Queue interrupted features to resume".to_string(),
        "leave" => "Leave the interrupted features stopped".to_string(),
        "merge" => iyakki_agent_api::merge_question(&f),
        "import" => iyakki_agent_api::import_question(),
        "auto_resume" => iyakki_agent_api::auto_resume_question(a.get("on").and_then(Value::as_bool).unwrap_or(false), &list(a, "agents")),
        _ => "Change your feature ledger".to_string(),
    }
}

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    use iyakki_agent_api::LedgerChange;
    let mut v = Vec::new();
    {
        let (ledger, user) = (cx.agent().host_probe().feature_ledger(cx.data_dir()), cx.user().to_string());
        v.push(Entry::read("Features", "features_status", "Read the person's own feature ledger: how many features, which are interrupted by a restart, and whether interrupted work resumes by itself. Read only.", no_args(), move |_| {
            let rows = ledger.rows(&user)?;
            let card = ledger.card(&user)?;
            let auto = ledger.auto_resume(&user)?;
            let mut out = vec![format!("{} features in your ledger, {} interrupted.", rows.len(), card.len())];
            for r in rows.iter().take(40) {
                out.push(format!("{}{} · {} · {} · {}", if r.orphan { "ORPHAN " } else { "" }, r.id, r.title, if r.merge.is_empty() { "-" } else { &r.merge }, if r.state.is_empty() { "-" } else { &r.state }));
            }
            for c in &card {
                out.push(format!("Interrupted: {} · {} · {} · {}", c.feature, c.title, c.cause, c.how));
            }
            out.push(if auto.enabled { format!("Automatic resume is on for: {}.", auto.agents.join(", ")) } else { "Automatic resume is off.".to_string() });
            Ok(out.join("\n"))
        }));
    }
    {
        let (ledger, user, e) = (cx.agent().host_probe().feature_ledger(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "action": {"type": "string", "enum": ["park", "note", "decide", "resume", "leave", "merge", "import", "auto_resume"]},
            "feature": {"type": "string"}, "text": {"type": "string"}, "why": {"type": "string"},
            "ids": {"type": "array", "items": {"type": "string"}},
            "on": {"type": "boolean"}, "agents": {"type": "array", "items": {"type": "string"}}
        }, "required": ["action"]});
        v.push(Entry::change("Features", "features_set", "Make one change to the person's own feature ledger: park, note, decide, resume, leave, merge, import or the automatic-resume setting. The person approves a card first; the card never shows the typed text.", schema, card, move |a| {
            let action = s(a, "action");
            let (feature, text, why, ids) = (s(a, "feature"), s(a, "text"), s(a, "why"), list(a, "ids"));
            let r = match action.as_str() {
                "park" => ledger.change(&user, LedgerChange::Park, &feature, &text, "", &[], true),
                "note" => ledger.change(&user, LedgerChange::Note, &feature, &text, "", &[], true),
                "decide" => ledger.change(&user, LedgerChange::Decide, &feature, &text, &why, &[], true),
                "resume" => ledger.change(&user, LedgerChange::Resume, "", "", "", &ids, true),
                "leave" => ledger.change(&user, LedgerChange::Leave, "", "", "", &[], true),
                "merge" => ledger.merge(&user, &feature, true),
                "import" => ledger.import(&user, true),
                "auto_resume" => {
                    let on = a.get("on").and_then(Value::as_bool).ok_or("say on: true or false")?;
                    ledger.set_auto_resume(&user, on, &list(a, "agents"), true)
                }
                other => return Err(format!("action is one of park, note, decide, resume, leave, merge, import, auto_resume (not {other:?})")),
            }?;
            // the audit line names the kind of change and never the typed words
            e.audit("features.chat", &format!("{action}: {}", if r.done { "done" } else { "not done" }));
            Ok(r.text)
        }));
    }
    v
}
