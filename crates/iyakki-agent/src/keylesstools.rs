//! The lead assistant's tools for the keyless "try it" model services (lane K, `keylessmodels`):
//! `keyless_list` and `keyless_models` read; `keyless_enable`, `keyless_disable` and `keyless_choose` ask every time.
//!
//! * `keyless_enable` shows the consent card (what leaves this computer, where, the limit, the logging, what happens at the limit) and
//!   approving it is the person's yes; it asks even in Auto mode and no session grant covers it (`hard_ask`), because it sends what the
//!   person writes to another company. `keyless_choose` also asks even in Auto mode: it decides which service sees the work.
//! * `keyless_models` contacts a service only after that yes. Nothing here takes or returns a key; there is none.
//! * To remove: delete this file and its tests, and the lines in `lib.rs` and `facets_b4.rs`.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use crate::keylessmodels::{service, Keyless, SERVICES};
use crate::providers::valid_model_name;

pub const READ_TOOLS: [&str; 2] = ["keyless_list", "keyless_models"];
pub const ASK_TOOLS: [&str; 3] = ["keyless_enable", "keyless_disable", "keyless_choose"];
/// Most ids returned to the model from one list.
pub const LIST_CAP: usize = 100;

pub fn is_keyless_tool(n: &str) -> bool {
    READ_TOOLS.contains(&n) || ASK_TOOLS.contains(&n)
}

pub struct KeylessTools {
    inner: Arc<dyn Tools>,
    kl: Keyless,
    person: String,
}

impl KeylessTools {
    pub fn new(inner: Arc<dyn Tools>, kl: Keyless, person: &str) -> KeylessTools {
        KeylessTools { inner, kl, person: person.to_string() }
    }

    fn svc(&self, args: &Value) -> Result<&'static crate::keylessmodels::Service, String> {
        let id = args.get("service").and_then(Value::as_str).unwrap_or("").trim();
        service(id).ok_or_else(|| format!("name the service: {}", SERVICES.iter().map(|s| s.id).collect::<Vec<_>>().join(" or ")))
    }

    fn model(&self, args: &Value) -> Result<String, String> {
        let m = args.get("model").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if !valid_model_name(&m) || m.starts_with("sk-") || m.starts_with("nvapi-") || m.starts_with("AIza") {
            return Err("name the model (an id from keyless_models)".into());
        }
        Ok(m)
    }

    fn card(&self, name: &str, args: &Value) -> Result<String, String> {
        let s = self.svc(args)?;
        match name {
            "keyless_enable" => self.kl.consent_card(s.id),
            "keyless_disable" => Ok(format!("Withdraw your yes to {}: nothing more is sent to it and your choice of its model is cleared.", s.name)),
            _ => {
                let m = self.model(args)?;
                Ok(format!("Use {} on {} for the assistant's answers: what you write will be sent there (you agreed to that service earlier; you can withdraw at any time).", m, s.name))
            }
        }
    }
}

impl Tools for KeylessTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_keyless_tool(&d.spec.name));
        let svc = json!({"type": "string", "description": "The keyless service: kilo (Kilo AI Gateway, free models) or ovh (OVHcloud AI Endpoints)."});
        let tool = |name: &str, description: &str, schema: Value, risk: Risk, untrusted: bool| ToolDef { spec: ToolSpec { name: name.into(), description: description.into(), schema }, risk, untrusted };
        v.push(tool("keyless_list", "List the keyless 'try it' model services (no key, no account) with whether the person agreed to each and the model they chose. Contacts nobody.", json!({"type": "object", "properties": {}}), Risk::Safe, false));
        v.push(tool("keyless_models", "List the chat models of a keyless service the person agreed to (Kilo: only the free ones). Contacts the service; refused until the person agreed.", json!({"type": "object", "properties": {"service": svc}, "required": ["service"]}), Risk::Safe, true));
        v.push(tool("keyless_enable", "Turn a keyless service on for the person. The person approves a card that says what leaves this computer, the shared limit, the logging and what happens at the limit; that approval is their yes. Always asks.", json!({"type": "object", "properties": {"service": svc}, "required": ["service"]}), Risk::Ask, false));
        v.push(tool("keyless_disable", "Withdraw the person's yes to a keyless service: nothing more is sent to it.", json!({"type": "object", "properties": {"service": svc}, "required": ["service"]}), Risk::Ask, false));
        v.push(tool("keyless_choose", "Choose the model of a keyless service the person agreed to for the assistant's answers. Always asks.", json!({"type": "object", "properties": {"service": svc, "model": {"type": "string", "description": "A model id from keyless_models."}}, "required": ["service", "model"]}), Risk::Ask, false));
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            "keyless_list" => {
                let line = |s: &crate::keylessmodels::ServiceStatus| {
                    let info = service(&s.id).map(|x| x.limit_words).unwrap_or("");
                    format!("{} ({}): {}{}; limit {info}", s.id, s.name, if s.on { "on" } else { "off" }, s.chosen_model.as_ref().map(|m| format!(", chosen {m}")).unwrap_or_default())
                };
                Ok(self.kl.status(&self.person).iter().map(line).collect::<Vec<_>>().join("\n"))
            }
            "keyless_models" => {
                let s = self.svc(args)?;
                let ids = self.kl.models(&self.person, s.id)?;
                let n = ids.len();
                let shown: Vec<&str> = ids.iter().take(LIST_CAP).map(String::as_str).collect();
                Ok(format!("{} offers {n} model(s):\n{}", s.name, shown.join("\n")))
            }
            "keyless_enable" => {
                let s = self.svc(args)?;
                // the approval of the card is the yes: this call only runs after it
                self.kl.enable(&self.person, s.id, true)?;
                Ok(format!("{} is on for you. Nothing is sent until you use it. Withdraw any time with keyless_disable.", s.name))
            }
            "keyless_disable" => {
                let s = self.svc(args)?;
                self.kl.disable(&self.person, s.id)?;
                Ok(format!("{} is off: nothing more is sent to it.", s.name))
            }
            "keyless_choose" => {
                let s = self.svc(args)?;
                let m = self.model(args)?;
                self.kl.choose(&self.person, s.id, &m)?;
                Ok(format!("The assistant will use {m} on {}.", s.name))
            }
            _ => self.inner.call(name, args),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        if ASK_TOOLS.contains(&name) {
            return match self.card(name, args) {
                Ok(c) => c.lines().next().unwrap_or("").to_string(),
                Err(e) => format!("{name} (invalid: {e})"),
            };
        }
        match name {
            "keyless_list" => "List the keyless model services".into(),
            "keyless_models" => "List the models of a keyless service".into(),
            _ => self.inner.describe(name, args),
        }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        if ASK_TOOLS.contains(&name) {
            return self.card(name, args).ok();
        }
        if READ_TOOLS.contains(&name) { None } else { self.inner.preview(name, args) }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if ASK_TOOLS.contains(&name) {
            return self.card(name, args).err();
        }
        if READ_TOOLS.contains(&name) { None } else { self.inner.refusal(name, args) }
    }

    fn pre_approved(&self, name: &str) -> bool {
        !is_keyless_tool(name) && self.inner.pre_approved(name)
    }

    fn approved_always(&self, name: &str) -> bool {
        !ASK_TOOLS.contains(&name) && self.inner.approved_always(name)
    }

    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        if ASK_TOOLS.contains(&name) { Some("agreeing to send your words to another service, withdrawing and choosing its model ask every time".into()) } else { self.inner.grant_blocker(name, args) }
    }
    fn grant_scope(&self, name: &str, args: &Value) -> String {
        self.inner.grant_scope(name, args)
    }
    fn unresolved_work(&self) -> Vec<String> {
        self.inner.unresolved_work()
    }
    fn begin_step(&self) {
        self.inner.begin_step()
    }
    fn should_end_run(&self) -> Option<String> {
        self.inner.should_end_run()
    }
    fn take_diagnosis(&self) -> Option<(String, String)> {
        self.inner.take_diagnosis()
    }
    fn note_external(&self, name: &str, args: &Value, ok: bool) {
        self.inner.note_external(name, args, ok)
    }
    fn take_notes(&self) -> Vec<String> {
        self.inner.take_notes()
    }
    fn jobs_running(&self) -> Vec<String> {
        self.inner.jobs_running()
    }
}
