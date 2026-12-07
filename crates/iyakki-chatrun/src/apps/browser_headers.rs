//! The Browser's request-header rules of one person: where the rule file is and how the values reach the person's vault (the apply step stays in the apps; moved with F-SDK-1483).
//! The code is in the trait crate (`iyakki_agent_api::header_vault`) so the core's served form shares it (KI-1097).

pub use iyakki_agent_api::header_vault::{rules_path_for, vault_values};
