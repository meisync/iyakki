//! What an app says about the tools and skills it exposes to the assistant, declared once, read by every consumer (F-ASSIST-58).
//!
//! An app (built in, or an installed package whose `app.json` carries an `assistant` section) hands over one [`AppDecl`]: its tools (the name, one line
//! "use when the person asks to ...", search words, group, approval class, argument schema, whether it is always loaded, the capability it needs) and its
//! skills (a Markdown how-to, trigger words, the tools it uses). The [`Registry`] checks it (unique names, size limits, the always-loaded budget, no clash with
//! a core tool) and keeps it. The consumers ask the registry and never keep a list of their own: the Claude Code bridge (`tools/list`), the built-in tool
//! loop (group), tool search, the Settings tools page, skill selection and the reachability gate.
//!
//! Plain data: no file, no socket, no clock. The text of a skill is handed in by the caller (it read the file named in the manifest).

mod model;
mod registry;

pub use model::{Approval, AppDecl, SkillDecl, ToolDecl, SEPARATOR};
pub use registry::{declared, from_manifest, global, Found, Registry, Source};

/// A declaration's limits. A package that goes over any of them is refused whole, with every reason.
pub const MAX_TOOLS_PER_APP: usize = 40;
pub const MAX_SKILLS_PER_APP: usize = 4;
pub const MAX_PURPOSE_CHARS: usize = 160;
pub const MAX_WORDS: usize = 12;
pub const MAX_WORD_CHARS: usize = 32;
pub const MAX_SKILL_BYTES: usize = 3950;
/// Always-loaded tools: at most this many from one app, this many in all, and this many of the total from installed packages (the built-in apps keep the rest).
pub const MAX_ALWAYS_PER_APP: usize = 2;
pub const MAX_ALWAYS_TOTAL: usize = 12;
pub const MAX_ALWAYS_FROM_PACKAGES: usize = 4;

#[cfg(test)]
mod tests;
