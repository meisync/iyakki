//! The chat tools of the layer versions (F-UPD-33 to 35); served by [`super::restarttools::RestartTools`] so the tool chain needs no new entry.
//!
//! * `layer_versions` (free, administrators): what each layer was built from, what does not fit, the patches (applied, pending, lost) and,
//!   with `history: true`, every change of a layer.
//! * `layer_rollback` (asks): take a layer back to the record it had before its newest patch, named by version and commit.
//!
//! The work is [`super::patch::layers_view`], [`super::patch::list`] and [`super::patch::rollback_layer`]: the same code as `iyakki dev info
//! --layers` and `iyakki dev patch rollback`. A change asks first, every time.

use iyakki_sec::policy::Policy;
use serde_json::{json, Value};

use super::patch::{self, Env};
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const VERSIONS: &str = "layer_versions";
pub const ROLLBACK: &str = "layer_rollback";

pub const BLOCKER: &str = "taking a layer back changes the program the device runs, so it asks every time";

pub fn is_ours(n: &str) -> bool {
    matches!(n, VERSIONS | ROLLBACK)
}

pub fn defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            spec: ToolSpec {
                name: VERSIONS.into(),
                description: "Show which version, commit and profile each layer of this device was built from (base, core, ui, apps), whether they fit together, the stored patches (applied, pending until the next start, or lost) and, with history true, every change of a layer. Administrators only.".into(),
                schema: json!({"type": "object", "properties": {"history": {"type": "boolean", "description": "also list every change: who, when, from which version to which, by image or patch, and why a check was overridden"}}}),
            },
            risk: Risk::Safe,
            untrusted: false,
        },
        ToolDef {
            spec: ToolSpec {
                name: ROLLBACK.into(),
                description: "Take one layer back to the record it had before its newest patch, by version and commit (not by guessing): the patch that brought the newest record is removed. The person approves a card first.".into(),
                schema: json!({"type": "object", "properties": {
                    "layer": {"type": "string", "description": "the layer: base, core, ui or apps"},
                    "version": {"type": "string", "description": "the version to go back to, from layer_versions"},
                    "commit": {"type": "string", "description": "the commit to go back to (at least 7 characters), from layer_versions"}
                }, "required": ["layer", "version", "commit"]}),
            },
            risk: Risk::Ask,
            untrusted: false,
        },
    ]
}

fn field<'a>(args: &'a Value, k: &str) -> &'a str {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim()
}

pub fn refusal(policy: &Policy, name: &str, args: &Value) -> Option<String> {
    if !policy.manage_settings {
        return Some("Only an administrator may see or change the layers of the system.".into());
    }
    if name == ROLLBACK {
        for k in ["layer", "version", "commit"] {
            if field(args, k).is_empty() {
                return Some(format!("say the {k} (layer_versions shows them)"));
            }
        }
        if field(args, "commit").len() < 7 {
            return Some("the commit needs at least 7 characters".into());
        }
    }
    None
}

pub fn describe(name: &str, args: &Value) -> String {
    if name == ROLLBACK {
        format!("Take the {} layer back to {} @ {}", field(args, "layer"), field(args, "version"), field(args, "commit"))
    } else {
        "Show the versions of the layers".into()
    }
}

pub fn preview(env: &Env, name: &str, args: &Value) -> Option<String> {
    if name != ROLLBACK {
        return None;
    }
    let layer = field(args, "layer");
    let eff = patch::effective_layers(env);
    let cur = eff.as_ref().and_then(|f| f.layers.iter().find(|l| l.layer == layer));
    Some(match cur {
        Some(c) => match (&c.via, &c.previous) {
            (iyakki_shared::layerrecord::Via::Patch { name }, Some(p)) => format!(
                "{layer} runs {} @ {} from the patch {name}. This removes the patch and goes back to {} @ {}. The program that runs now changes at once only if the patch was applied live; otherwise at the next start.",
                c.version,
                c.commit,
                p.version,
                p.commit.chars().take(7).collect::<String>()
            ),
            _ => format!("{layer} {} @ {} came with the image: there is nothing to go back to here.", c.version, c.commit),
        },
        None => format!("This system has no record of a layer called {layer}."),
    })
}

/// The words of `layer_versions`, one line each: the layers, the mismatches, the state of each patch (applied, pending, not applied and why) and,
/// when asked, the history newest first. The chat tool and the Settings page (F-UPD-34, F-UPD-35) read the same lines.
pub fn report_lines(env: &Env, history: bool) -> Vec<String> {
    let v = patch::layers_view(env);
    let mut out = Vec::new();
    if v["known"] != true {
        out.push("This device keeps no layer record (/etc/iyakki/layers.json), so layer versions cannot be checked.".to_string());
    }
    out.extend(v["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
    out.extend(v["mismatches"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|m| format!("MISMATCH: {m}")));
    let l = patch::list(env);
    for p in l["patches"].as_array().into_iter().flatten() {
        out.push(format!("patch {}: {}{}", p["id"].as_str().unwrap_or(""), p["state"].as_str().unwrap_or(""), p["why"].as_str().filter(|w| !w.is_empty()).map(|w| format!(" ({w})")).unwrap_or_default()));
    }
    if history {
        out.extend(v["history"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|h| format!("history: {h}")));
        if let Some(e) = v["history_error"].as_str() {
            out.push(format!("history: could not be read: {e}"));
        }
    }
    out
}

pub fn call(env: &Env, audit: &dyn Fn(&str, &str), user: &str, name: &str, args: &Value) -> Result<String, String> {
    if name == VERSIONS {
        let mut out = String::new();
        for l in report_lines(env, args.get("history").and_then(Value::as_bool) == Some(true)) {
            out.push_str(&l);
            out.push('\n');
        }
        return Ok(out);
    }
    let r = patch::rollback_layer(env, field(args, "layer"), Some(field(args, "version")), Some(field(args, "commit")), user)?;
    audit("devmode.layer.rollback", &format!("{} to {} @ {} (chat)", field(args, "layer"), field(args, "version"), field(args, "commit")));
    let mut said = r["message"].as_str().unwrap_or("done").to_string();
    for w in r["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        said.push_str(&format!(" Warning: {w}"));
    }
    Ok(said)
}
