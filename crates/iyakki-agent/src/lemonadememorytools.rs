//! The lead assistant's tools for Lemonade's memory (KI-50401; F-AI-22): `lemonade_memory_status` says which models are loaded, where each
//! lives (on the NVIDIA card or in RAM) and how long an unused model stays; `lemonade_keep_loaded_set` changes that time (2, 5 or 15 minutes,
//! or always); `lemonade_unload_now` takes every model out of memory at once. The status is free; the two changes ask.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use crate::lemonade_residency::KeepLoaded;

pub const STATUS_TOOL: &str = "lemonade_memory_status";
pub const KEEP_TOOL: &str = "lemonade_keep_loaded_set";
pub const UNLOAD_TOOL: &str = "lemonade_unload_now";

pub fn is_tool(n: &str) -> bool {
    n == STATUS_TOOL || n == KEEP_TOOL || n == UNLOAD_TOOL
}

/// What the tools need from the machine (a fake in tests).
pub trait Backend: Send + Sync {
    /// Every loaded model with where it lives, and the setting.
    fn status(&self) -> Result<String, String>;
    /// Keep the choice; the plain result line.
    fn set_keep(&self, k: KeepLoaded) -> Result<String, String>;
    /// Unload every model now; the plain result line.
    fn unload_now(&self) -> Result<String, String>;
}

pub struct LemonadeMemoryTools {
    inner: Arc<dyn Tools>,
    backend: Arc<dyn Backend>,
}

fn parse(args: &Value) -> Result<KeepLoaded, String> {
    let w = match args.get("keep") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    KeepLoaded::parse(&w).ok_or_else(|| format!("`{w}` is not a choice; use 2, 5, 15 (minutes) or always"))
}

impl LemonadeMemoryTools {
    pub fn new(inner: Arc<dyn Tools>, backend: Arc<dyn Backend>) -> LemonadeMemoryTools {
        LemonadeMemoryTools { inner, backend }
    }
}

impl Tools for LemonadeMemoryTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_tool(&d.spec.name));
        let none = json!({"type": "object", "properties": {}});
        v.push(ToolDef { spec: ToolSpec { name: STATUS_TOOL.into(), description: "Say which models Lemonade holds in memory, where each lives (on the GPU with the card's name, or in RAM) and after how long an unused model is unloaded. Changes nothing.".into(), schema: none.clone() }, risk: Risk::Safe, untrusted: false });
        v.push(ToolDef {
            spec: ToolSpec {
                name: KEEP_TOOL.into(),
                description: "Choose how long Lemonade keeps a model in memory without use: 2, 5 (default) or 15 minutes, or always. The person approves. An unloaded model loads again by itself on its next use.".into(),
                schema: json!({"type": "object", "properties": {"keep": {"type": "string", "enum": ["2", "5", "15", "always"]}}, "required": ["keep"]}),
            },
            risk: Risk::Ask,
            untrusted: false,
        });
        v.push(ToolDef { spec: ToolSpec { name: UNLOAD_TOOL.into(), description: "Unload every model from Lemonade's memory now (frees RAM and the card's memory). The person approves. Each model loads again by itself on its next use; nothing is deleted.".into(), schema: none }, risk: Risk::Ask, untrusted: false });
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            STATUS_TOOL => self.backend.status(),
            KEEP_TOOL => self.backend.set_keep(parse(args)?),
            UNLOAD_TOOL => self.backend.unload_now(),
            _ => self.inner.call(name, args),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        match name {
            KEEP_TOOL => match parse(args) {
                Ok(k) => format!("Keep Lemonade's models loaded: {}", k.label()),
                Err(e) => format!("{name} (invalid: {e})"),
            },
            UNLOAD_TOOL => "Unload every model from Lemonade's memory now".into(),
            STATUS_TOOL => "Show where Lemonade's models live".into(),
            _ => self.inner.describe(name, args),
        }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if name == KEEP_TOOL { parse(args).err() } else { self.inner.refusal(name, args) }
    }
    fn pre_approved(&self, name: &str) -> bool {
        !is_tool(name) && self.inner.pre_approved(name)
    }
    fn approved_always(&self, name: &str) -> bool {
        self.inner.approved_always(name)
    }
    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        if is_tool(name) { None } else { self.inner.preview(name, args) }
    }
    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        self.inner.grant_blocker(name, args)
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
}

/// The backend over a machine ([`crate::lemonade_residency::Ops`]) and the data folder that keeps the choice: the real one in the core, and
/// the same code over the test's machine in the tests (no second stand-in for the tools).
pub struct OpsBackend<O> {
    pub data: std::path::PathBuf,
    pub ops: std::sync::Mutex<O>,
}

/// The real backend: the Lemonade on this computer and the choice on the data volume.
pub fn real(svc: &crate::services::Services, user: &str) -> OpsBackend<crate::lemonade_residency::RealOps> {
    let data = svc.dir().to_path_buf();
    OpsBackend { ops: std::sync::Mutex::new(crate::lemonade_residency::RealOps { data: data.clone(), user: user.to_string() }), data }
}

impl<O: crate::lemonade_residency::Ops + Send> Backend for OpsBackend<O> {
    fn status(&self) -> Result<String, String> {
        let mut ops = self.ops.lock().unwrap_or_else(|e| e.into_inner());
        crate::lemonade_residency::status(&mut *ops, crate::lemonade_residency::keep_loaded(&self.data))
    }
    fn set_keep(&self, k: KeepLoaded) -> Result<String, String> {
        crate::lemonade_residency::set_keep_loaded(&self.data, k)?;
        Ok(format!("Keep the model loaded: {}. {}", k.label(), k.sentence()))
    }
    fn unload_now(&self) -> Result<String, String> {
        let mut ops = self.ops.lock().unwrap_or_else(|e| e.into_inner());
        crate::lemonade_residency::unload_now(&mut *ops)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lemonade_residency::tests::{health, model, reached, Fake};
    use crate::lemonade_residency::keep_loaded;
    use std::collections::VecDeque;

    struct Nothing;
    impl Tools for Nothing {
        fn defs(&self) -> Vec<ToolDef> {
            vec![]
        }
        fn call(&self, n: &str, _: &Value) -> Result<String, String> {
            Err(format!("no {n}"))
        }
        fn describe(&self, n: &str, _: &Value) -> String {
            n.into()
        }
    }

    #[test]
    fn the_status_is_free_the_two_changes_ask_and_a_wrong_time_is_refused() {
        // the real backend code over the test's machine: a chat model on the card, then nothing after the unload; the choice in a real file
        let root = iyakki_testkit::TestRoot::new("lemonade-tools");
        let two = Some(health(vec![model("Qwen", "llm", 10, false), model("kokoro-v1", "tts", 11, false)]));
        let machine = Fake { healths: VecDeque::from([two.clone(), two.clone(), two, Some(health(vec![]))]), info: Some(reached()), sizes: [("Qwen".to_string(), 3379u64)].into_iter().collect(), ..Default::default() };
        let backend = Arc::new(OpsBackend { data: root.path().to_path_buf(), ops: std::sync::Mutex::new(machine) });
        let t = LemonadeMemoryTools::new(Arc::new(Nothing), backend.clone());
        let defs = t.defs();
        assert_eq!(defs.len(), 3);
        assert!(defs.iter().any(|d| d.spec.name == STATUS_TOOL && d.risk == Risk::Safe));
        assert!(defs.iter().any(|d| d.spec.name == KEEP_TOOL && d.risk == Risk::Ask));
        assert!(defs.iter().any(|d| d.spec.name == UNLOAD_TOOL && d.risk == Risk::Ask));
        let said = t.call(STATUS_TOOL, &json!({})).unwrap();
        assert!(said.contains("Qwen (llm) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 3.3 GB of 8.0 GB.") && said.contains("Keep the model loaded: 5 min."), "{said}");
        for bad in [json!({"keep": "3"}), json!({"keep": "never"}), json!({})] {
            assert!(t.refusal(KEEP_TOOL, &bad).unwrap().contains("2, 5, 15"), "{bad}");
            assert!(t.call(KEEP_TOOL, &bad).is_err());
        }
        assert_eq!(keep_loaded(root.path()), KeepLoaded::Min5, "a refused word changes nothing");
        assert!(t.call(KEEP_TOOL, &json!({"keep": "15"})).unwrap().starts_with("Keep the model loaded: 15 min. A model leaves memory after 15 min without use"));
        assert_eq!(keep_loaded(root.path()), KeepLoaded::Min15);
        t.call(KEEP_TOOL, &json!({"keep": 2})).unwrap();
        assert_eq!(keep_loaded(root.path()), KeepLoaded::Min2, "a number is taken as well as a word");
        assert!(t.call(KEEP_TOOL, &json!({"keep": "always"})).unwrap().contains("stay in memory"));
        assert!(t.call(STATUS_TOOL, &json!({})).unwrap().contains("Keep the model loaded: always."));
        assert_eq!(t.describe(KEEP_TOOL, &json!({"keep": "2"})), "Keep Lemonade's models loaded: 2 min");
        assert!(t.call(UNLOAD_TOOL, &json!({})).unwrap().starts_with("Unloaded Qwen, kokoro-v1: Lemonade holds no model in memory now."));
        assert_eq!(backend.ops.lock().unwrap().unloads, [None], "one unload call for all");
        assert!(!t.pre_approved(KEEP_TOOL) && !t.pre_approved(UNLOAD_TOOL) && !t.pre_approved(STATUS_TOOL));
        assert!(t.call("something_else", &json!({})).unwrap_err().contains("no something_else"), "other tools go to the chain");
    }
}
