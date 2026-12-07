//! Fleet work: the model. See docs/development/FLEET-WORK-DESIGN.md (why) and docs/development/FLEET-WORK-API.md (every message and field).
//!
//! Pure: no socket, no clock (every call takes the caller's tick), no randomness outside [`sim`] (seeded). The one file code is [`file`] (the ledger on disk).

pub mod command;
pub mod dag;
pub mod file;
pub mod host;
pub mod ids;
pub mod ledger;
pub mod master;
pub mod msg;
pub mod sim;
pub mod spec;
pub mod state;
pub mod transfer;

pub use command::{Command, HostPolicy, Suggestion};
pub use host::{DrainState, Effect, HostAgent, HostJob, HostOut, JobPhase};
pub use ids::*;
pub use master::{Config, Master, PlanLine, PlanStatus, QuietRule, Watch, WorkDigest, WorkStatus};
pub use msg::*;
pub use spec::*;
pub use state::*;
