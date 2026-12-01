//! The FLOWS app's port over the account's flows jobs (F-SDK-3010). It was in `iyakki-apps` (`flows_sdk.rs`, `flows_port.rs`), which the agent may not use;
//! the browser tile host (`iyakki-agent`, `webservice/tileflows.rs`) and the shell now share this one copy.
//!
//! * [`jobs::JobsPort`]: the jobs of the account as the model crate's traits (every method forwards one call).
//! * [`consent`]: the assistant's browser questions between the agent's request and the INBOX app's mirror (F-SDK-2802).
//! * [`port::CoreFlowsPort`]: the SDK's `FlowsPort` over those jobs, with the conversions of runs, steps, drafts, versions and webhooks to the app's plain text.

pub mod consent;
pub mod jobs;
pub mod port;
pub mod text;
