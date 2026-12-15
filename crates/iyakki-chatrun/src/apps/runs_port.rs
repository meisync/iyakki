//! The conversions between the run store's records and the tile API's plain mirrors (the RUNS tile's ports and the chat's `runs_*` tools both use them).

use iyakki_shared::agent::RunEvent;
use iyakki_shared::runs::{Integrity, RunLog, RunMeta};
use iyakki_tile_api::runs as api;

pub fn to_meta(m: &RunMeta) -> api::RunMeta {
    api::RunMeta { id: m.id.clone(), started: m.started, prompt: m.prompt.clone(), status: m.status.clone(), tool_calls: m.tool_calls, task_id: m.task_id.clone(), row: m.row.clone(), agent: m.agent.clone() }
}

pub fn to_event(e: &RunEvent) -> api::RunEvent {
    match e {
        RunEvent::Model { text, calls } => api::RunEvent::Model { text: text.clone(), calls: calls.iter().map(|c| api::Call { name: c.name.clone(), args_text: c.args.to_string() }).collect() },
        RunEvent::Approval { summary, detail, .. } => api::RunEvent::Approval { summary: summary.clone(), detail: detail.clone() },
        RunEvent::Decision { name, approved, by, .. } => api::RunEvent::Decision { name: name.clone(), approved: *approved, by: by.clone() },
        RunEvent::ToolResult { name, ok, text, .. } => api::RunEvent::ToolResult { name: name.clone(), ok: *ok, text: text.clone() },
        RunEvent::Usage { tokens, cost_cents, files, seconds } => api::RunEvent::Usage { tokens: *tokens, cost_cents: *cost_cents, files: *files, seconds: *seconds },
        RunEvent::Note { text } => api::RunEvent::Note { text: text.clone() },
        RunEvent::Timing { first_token_ms, first_text_ms, total_ms, model_ms, tools_ms, overhead_ms, thinking_ms, .. } => {
            api::RunEvent::Timing { first_token_ms: *first_token_ms, first_text_ms: *first_text_ms, total_ms: *total_ms, model_ms: *model_ms, tools_ms: *tools_ms, overhead_ms: *overhead_ms, thinking_ms: *thinking_ms }
        }
        RunEvent::Final { text } => api::RunEvent::Final { text: text.clone() },
        RunEvent::Failed { error } => api::RunEvent::Failed { error: error.clone() },
        RunEvent::Stopped { reason } => api::RunEvent::Stopped { reason: reason.clone() },
        RunEvent::Delta { .. } | RunEvent::Thinking { .. } | RunEvent::Budget { .. } | RunEvent::Blocked { .. } => api::RunEvent::Hidden,
    }
}

pub fn to_log(l: &RunLog) -> api::RunLog {
    api::RunLog { id: l.id.clone(), prompt: l.prompt.clone(), events: l.events.iter().map(to_event).collect() }
}

pub fn to_integrity(i: &Integrity) -> api::Integrity {
    match i {
        Integrity::Verified => api::Integrity::Verified,
        Integrity::Tampered(w) => api::Integrity::Tampered(w.clone()),
    }
}
