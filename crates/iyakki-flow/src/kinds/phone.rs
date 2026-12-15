//! The phone steps: `phone_send` (a text message) and `phone_call` (a call; the kind ids follow the registry contract, lower case and underscore, so they are not spelled `phone.send`) over the person's chosen Bluetooth phone (D-BT-PHONE-2,
//! docs/development/BT-PHONE-PLAN.md).
//!
//! The engine holds NO rule about who may be reached. The step names ONE number, written in the step itself (never taken from an earlier step, so
//! text that came from the web, a file or a message can never choose the recipient), and the host asks the person's phone facet, which refuses unless
//! the person approved THIS flow once for exactly these numbers and for send, call or both, with the digest of the phone steps as they are now. An
//! edit of the steps, a number removed from the person's list, the hourly cap or a phone that is not connected stops the run with a reason AND
//! an INBOX note (never silence). The text may be built from earlier steps; it is only data.
//!
//! To remove: delete this file, its lines in `kinds/mod.rs`, `host.rs` (`PhoneStepRequest`, `phone_step`) and the tests.

use std::sync::Arc;

use serde_json::{json, Value};

use super::*;
use crate::host::{Notice, PhoneStepRequest};

pub fn register(r: &mut Registry) {
    r.register(Arc::new(PhoneKind { send: true }));
    r.register(Arc::new(PhoneKind { send: false }));
}

fn plain_number(raw: &str) -> Option<String> {
    let mut o = String::new();
    for (i, c) in raw.trim().chars().enumerate() {
        match c {
            ' ' | '-' | '.' | '(' | ')' => {}
            '+' if i == 0 => o.push('+'),
            d if d.is_ascii_digit() => o.push(d),
            _ => return None,
        }
    }
    let n = o.trim_start_matches('+').len();
    ((3..=15).contains(&n)).then_some(o)
}

/// What the person approves: the phone steps of a flow (their ids, kinds, numbers and text templates). Other steps do not count.
pub fn phone_digest(flow: &Flow) -> String {
    let mut steps: Vec<String> = flow.nodes.iter().filter(|n| n.kind.starts_with("phone_")).map(|n| format!("{}|{}|{}|{}", n.id, n.kind, plain_number(s(&n.config, "to")).unwrap_or_default(), s(&n.config, "text"))).collect();
    steps.sort();
    let text = steps.join("\n");
    let run = |seed: u64| text.bytes().fold(seed, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{:016x}{:016x}", run(0xcbf29ce484222325), run(0x84222325cbf29ce4))
}

struct PhoneKind {
    send: bool,
}

impl NodeKind for PhoneKind {
    fn id(&self) -> &'static str {
        if self.send { "phone_send" } else { "phone_call" }
    }
    fn label(&self) -> &'static str {
        if self.send { "Phone: send a text" } else { "Phone: call" }
    }
    fn blurb(&self) -> &'static str {
        if self.send {
            "Sends a text message through your phone to ONE number written in the step. The flow must be approved once for the phone first."
        } else {
            "Calls ONE number written in the step through your phone. The flow must be approved once for the phone first."
        }
    }
    fn category(&self) -> &'static str {
        "Run"
    }
    fn schema(&self) -> Vec<Field> {
        let mut v = vec![Field::new("to", "Number", FieldKind::Text, "written here, never from an earlier step; it must be in your allowed numbers and named in the flow's phone approval").required()];
        if self.send {
            v.push(Field::new("text", "Text", FieldKind::Multiline, "may use {{ templates }}; text from other steps is only data").required());
        }
        v
    }
    fn validate(&self, node: &Node, _f: &Flow) -> Vec<Issue> {
        let mut v = Vec::new();
        let to = s(&node.config, "to");
        if to.trim().is_empty() {
            v.push(Issue::error(&node.id, "give the number"));
        } else if to.contains("{{") {
            v.push(Issue::error(&node.id, "the number must be written in the step, not taken from an earlier step"));
        } else if plain_number(to).is_none() {
            v.push(Issue::error(&node.id, "that is not a plain phone number (digits and a leading +)"));
        }
        if self.send && s(&node.config, "text").trim().is_empty() {
            v.push(Issue::error(&node.id, "write the text"));
        }
        if !self.send && !s(&node.config, "text").is_empty() {
            v.push(Issue::error(&node.id, "a call has no text"));
        }
        v
    }
    fn can_fail(&self) -> bool {
        true
    }
    fn run(&self, cx: &NodeCx, _node: &Node, cfg: &Value) -> NodeResult {
        let to = plain_number(s(cfg, "to")).ok_or_else(|| NodeError::new("the number of the phone step is not a plain phone number"))?;
        let attended = super::camera::run_is_attended(cx.ctx);
        let req = PhoneStepRequest {
            flow_id: cx.flow.id.clone(),
            run_id: cx.run_id.to_string(),
            node_id: cx.node_id.to_string(),
            action: if self.send { "send" } else { "call" }.into(),
            to: to.clone(),
            text: if self.send { s(cfg, "text").to_string() } else { String::new() },
            digest: phone_digest(cx.flow),
            attended,
        };
        match cx.host.phone_step(&req, cx.cancel) {
            Ok(r) => {
                for l in r.log.iter().take(10) {
                    cx.log(l);
                }
                cx.log(format!("phone: {} to {to}{}", if self.send { "text sent" } else { "call placed" }, if attended { "" } else { " (nobody started this run)" }));
                Ok(NodeOutput::out(json!({"action": req.action, "to": to})))
            }
            Err(e) => {
                let n = Notice {
                    title: format!("The phone step of {} stopped", cx.flow.name),
                    body: e.message.clone(),
                    level: "error".into(),
                    flow_id: cx.flow.id.clone(),
                    run_id: cx.run_id.to_string(),
                    needs_you: true,
                };
                let _ = cx.host.notify(&n);
                Err(e)
            }
        }
    }
    fn classify_error(&self, e: &NodeError, _n: &Node) -> ErrClass {
        // a refusal is not mended by trying again
        let _ = e;
        ErrClass::Permanent
    }
    fn describe(&self, node: &Node) -> String {
        format!("{} {}", if self.send { "send a text to" } else { "call" }, s(&node.config, "to"))
    }
}
