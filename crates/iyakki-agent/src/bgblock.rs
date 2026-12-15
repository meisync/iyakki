//! A background run that cannot go on says so and WAITS in the background (F-IDE-163, owner 2026-12-10).
//!
//! WHAT: the model-facing tool `report_blocked` ([`BlockedTool`], a wrapper over the run's tools), the gate its call waits on ([`BlockGate`]) and the words
//! the agent is told ([`INSTRUCTION`]). The agent calls the tool with a kind (`needs_answer`, `needs_secret`, `needs_tool`, `failed_dependency`, `refused`,
//! `other`), the reason and what it needs; the call BLOCKS (no timer, no CPU, no polling) until the person answers through the existing approval path
//! (the work inbox: allow, deny, or a typed answer for the kinds that take words) or the run is stopped. The answer is the tool's result, so the agent goes on
//! exactly where it was. While it waits the run's file says `blocked` with the reason, the run holds no slot of the running limit and the core's driver
//! thread of the run is gone (`bgruns.rs` parks the handle).
//!
//! WHAT IT IS NOT: a secret typed into a message (the kind `needs_secret` takes only allow, after the person stored the secret in the vault themselves),
//! nor a way around an approval: the person's own press is the only thing that releases the gate.
//!
//! HOW TO REMOVE: delete this file, `bgblock_tests.rs`, the `mod` line, the `blocked` parts of `bgruns.rs` and the `wrap` line in `bgruns::HubStarter`.

use std::sync::{Arc, Condvar, Mutex};

use crate::chat::ToolSpec;
use iyakki_shared::agent::{Risk, ToolDef, Tools};
use serde_json::{json, Value};

use crate::bgruns::BgRuns;

/// The name of the tool the agent calls.
pub const TOOL: &str = "report_blocked";
/// The card id of a block the run's own tool raised.
pub const CARD: &str = "blocked";

/// Why a run is blocked: what the person has to do about it.
pub const KINDS: [&str; 6] = ["needs_answer", "needs_secret", "needs_tool", "failed_dependency", "refused", "other"];

/// What the agent is told besides its goal (appended to the prompt of a background run).
pub const INSTRUCTION: &str = "\n\nIf you cannot go on without the person (a question only they can answer, a credential or secret you do not have, a tool that is missing, a dependency or a test you cannot fix, or an approval that was refused), do NOT loop and do NOT guess: call the tool report_blocked once with the kind, the reason ('I am blocked because ...') and what you need ('I need ...'). It waits for the person and returns their answer; then go on from where you were.";

/// A kind from the list, or `other` for anything else.
pub fn kind_of(k: &str) -> &'static str {
    KINDS.iter().copied().find(|x| *x == k.trim()).unwrap_or("other")
}

enum Gate {
    Waiting,
    Answered(Result<String, String>),
}

/// The wait of one blocked call: the tool's thread sleeps on it until the person answers or the run is stopped.
pub struct BlockGate {
    m: Mutex<Gate>,
    cv: Condvar,
}

impl BlockGate {
    pub fn new() -> Arc<BlockGate> {
        Arc::new(BlockGate { m: Mutex::new(Gate::Waiting), cv: Condvar::new() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Gate> {
        self.m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sleep until the answer comes. No timer: a block waits as long as the person takes.
    pub fn wait(&self) -> Result<String, String> {
        let mut g = self.lock();
        loop {
            match &*g {
                Gate::Answered(r) => return r.clone(),
                Gate::Waiting => g = self.cv.wait(g).unwrap_or_else(std::sync::PoisonError::into_inner),
            }
        }
    }

    /// The person's answer (once; a second answer is ignored).
    pub fn answer(&self, r: Result<String, String>) {
        let mut g = self.lock();
        if matches!(*g, Gate::Waiting) {
            *g = Gate::Answered(r);
            self.cv.notify_all();
        }
    }

    /// The run was stopped: the call returns with the words.
    pub fn cancel(&self) {
        self.answer(Err("the run was stopped while it was blocked".into()));
    }
}

/// The run's tools plus `report_blocked`. Every other call goes down unchanged.
pub struct BlockedTool {
    inner: Arc<dyn Tools>,
    runs: Arc<BgRuns>,
    user: String,
    run: String,
}

impl BlockedTool {
    pub fn new(inner: Arc<dyn Tools>, runs: Arc<BgRuns>, user: &str, run: &str) -> BlockedTool {
        BlockedTool { inner, runs, user: user.to_string(), run: run.to_string() }
    }

    fn def() -> ToolDef {
        ToolDef {
            spec: ToolSpec {
                name: TOOL.into(),
                description: "Say that you are blocked and wait for the person: the run parks in the background (it holds no slot) and this call returns the person's answer. Use it instead of looping or guessing when you need an answer, a secret from the vault, a missing tool, a failed dependency or test fixed, or an approval that was refused.".into(),
                schema: json!({"type": "object", "properties": {
                    "kind": {"type": "string", "enum": KINDS, "description": "why you are blocked"},
                    "reason": {"type": "string", "description": "I am blocked because ... (one or two sentences)"},
                    "need": {"type": "string", "description": "I need ... (what the person must give or do)"}
                }, "required": ["kind", "reason"]}),
            },
            risk: Risk::Safe,
            untrusted: false,
        }
    }
}

fn text(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

impl Tools for BlockedTool {
    fn defs(&self) -> Vec<ToolDef> {
        let mut d = self.inner.defs();
        d.push(Self::def());
        d
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if name != TOOL {
            return self.inner.call(name, args);
        }
        let reason = text(args, "reason");
        if reason.is_empty() {
            return Err("say why you are blocked: `reason`".into());
        }
        let gate = self.runs.raise_block(&self.user, &self.run, kind_of(&text(args, "kind")), &reason, &text(args, "need"));
        gate.wait()
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        if name != TOOL {
            return self.inner.describe(name, args);
        }
        format!("Blocked: {}", text(args, "reason").chars().take(120).collect::<String>())
    }
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
}

#[cfg(test)]
#[path = "bgblock_tests.rs"]
mod tests;
