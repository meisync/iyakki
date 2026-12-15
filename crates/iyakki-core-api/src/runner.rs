//! The project runner of the core (F-SDK-6201, slice 1): what lets a BOARD that has no AI IDE run the project's `test` and `coverage` commands.
//! Running a project's command is the strictest thing an app can ask of the core, so the rules are narrow and kept in this one file:
//!
//! * **Only the project's own config.** The commands are read by the core from `commands.test` and `commands.coverage` of the workspace's own
//!   `.iyakki/project.json` ([`ProjectConfig`] is the core's reader). Any other key (`deploy`, ...) is never offered and never run.
//! * **No free text from the screen.** The screen sends a [`Kind`] (`test` or `coverage`, nothing else parses) and a workspace name; it never sends
//!   a command, an argument, a folder or an environment.
//! * **Plain words only.** A command is a program and its arguments split on spaces; a shell character (`; & | $ \` < > ( ) { } * ? ! " ' \\`, a newline)
//!   makes the whole config entry refused, and no shell is ever started ([`Exec`] takes the argument list).
//! * **The person says yes to the exact line**, every time ([`Approver`]); a no starts nothing and is audited.
//! * **Audit by name:** `runner.test`/`runner.coverage` with the workspace and `passed` or `failed`, `runner.denied` and `runner.refused`; never the
//!   command line and never a line of its output.
//! * **The output is bounded** to its last [`MAX_OUTPUT`] bytes (the cut is said).
//!
//! What is NOT here (a later row, F-SDK-9001): the served object `CoreRunner` in `iyakki-ui-rpc`, the real [`ProjectConfig`] over the account's file rules,
//! the real [`Exec`] (a child process with the account's rights, a time limit and no network unless the project's setting says so) and the board's port using it.
//! This crate does no IO. How to remove: delete this module, its line in `lib.rs` and its lines in `docs/development/core-surface.txt`.

use std::sync::Arc;

/// What may be run: the two named commands of a project, nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Test,
    Coverage,
}

impl Kind {
    /// `test` or `coverage`, exactly; anything else (a command line, a different case, a space) is not a kind.
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "test" => Some(Kind::Test),
            "coverage" => Some(Kind::Coverage),
            _ => None,
        }
    }
    /// The word the config key, the audit line and the card use.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Test => "test",
            Kind::Coverage => "coverage",
        }
    }
}

/// One command of a project as its config names it: the kind and the program with its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub kind: Kind,
    pub argv: Vec<String>,
}

/// The longest output kept (the end of it).
pub const MAX_OUTPUT: usize = 64 * 1024;
const MAX_ARGS: usize = 32;
const MAX_LINE: usize = 1000;
const SHELL_CHARS: &[char] = &[';', '&', '|', '$', '`', '<', '>', '(', ')', '{', '}', '*', '?', '!', '"', '\'', '\\', '\n', '\r'];

fn plain(kind: Kind, line: &str) -> Result<Vec<String>, String> {
    let bad = || format!("the {} command in .iyakki/project.json must be a plain program and its arguments (no quotes, pipes, redirects or other shell characters)", kind.name());
    if line.len() > MAX_LINE || line.chars().any(|c| SHELL_CHARS.contains(&c) || c.is_control()) {
        return Err(bad());
    }
    let argv: Vec<String> = line.split_whitespace().map(String::from).collect();
    if argv.is_empty() || argv.len() > MAX_ARGS {
        return Err(bad());
    }
    Ok(argv)
}

/// The commands a project's `.iyakki/project.json` names: `commands.test` and `commands.coverage` only. A key that is not text, or a text with a shell
/// character, refuses the whole file in words (so a half-trusted config is never half-run).
pub fn commands_from_config(json: &str) -> Result<Vec<Command>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!(".iyakki/project.json is not valid: {e}"))?;
    let mut out = Vec::new();
    let Some(cmds) = v.get("commands").and_then(|c| c.as_object()) else { return Ok(out) };
    for kind in [Kind::Test, Kind::Coverage] {
        match cmds.get(kind.name()) {
            None => {}
            Some(serde_json::Value::String(s)) if s.trim().is_empty() => {}
            Some(serde_json::Value::String(s)) => out.push(Command { kind, argv: plain(kind, s)? }),
            Some(_) => return Err(format!("the {} command in .iyakki/project.json must be text", kind.name())),
        }
    }
    Ok(out)
}

/// The core's reader of a workspace's own config (the account's file rules decide whether it may be read). The screen names the workspace only.
pub trait ProjectConfig: Send + Sync {
    fn project_json(&self, workspace: &str) -> Result<String, String>;
}

/// The person's yes or no on the card that shows the exact line. `true` only for a yes given now.
pub trait Approver: Send + Sync {
    fn approve(&self, user: &str, workspace: &str, kind: Kind, line: &str) -> bool;
}

/// What a finished run gives back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOutput {
    pub code: i32,
    pub text: String,
}

/// Starts the program (no shell) in the workspace folder and waits for it; the real one is the core's own child runner.
pub trait Exec: Send + Sync {
    fn run(&self, argv: &[String], workspace: &str) -> Result<RunOutput, String>;
}

/// What an app (a board with no IDE) may ask of the runner for the person it was opened by.
pub trait RunnerFacet: Send + Sync {
    /// The commands the workspace's config offers, as `(kind, the line the card will show)`.
    fn commands(&self, workspace: &str) -> Result<Vec<(Kind, String)>, String>;
    /// Run one named command after the person said yes; the output is bounded.
    fn run(&self, workspace: &str, kind: Kind) -> Result<RunOutput, String>;
}

/// The audit sink: who, the action (`runner.test`, ...) and the subject (a workspace name and a word), names only.
pub type AuditSink = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// The runner for one person: reads the config, asks, runs and audits in the same call, so no app can skip a step.
pub struct AuditedRunner {
    user: String,
    config: Arc<dyn ProjectConfig>,
    approver: Arc<dyn Approver>,
    exec: Arc<dyn Exec>,
    audit: AuditSink,
}

impl AuditedRunner {
    pub fn new(user: &str, config: Arc<dyn ProjectConfig>, approver: Arc<dyn Approver>, exec: Arc<dyn Exec>, audit: AuditSink) -> AuditedRunner {
        AuditedRunner { user: user.into(), config, approver, exec, audit }
    }

    fn line(&self, action: &str, subject: &str) {
        (self.audit)(&self.user, action, subject);
    }

    fn read(&self, workspace: &str) -> Result<Vec<Command>, String> {
        commands_from_config(&self.config.project_json(workspace)?)
    }
}

/// Keep the end of `text` within [`MAX_OUTPUT`] bytes (on a character boundary) and say so when something was cut.
fn bounded(text: String) -> String {
    if text.len() <= MAX_OUTPUT {
        return text;
    }
    let mut from = text.len() - MAX_OUTPUT;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    format!("[output cut: only the last {} KiB is kept]\n{}", MAX_OUTPUT / 1024, &text[from..])
}

impl RunnerFacet for AuditedRunner {
    fn commands(&self, workspace: &str) -> Result<Vec<(Kind, String)>, String> {
        Ok(self.read(workspace)?.into_iter().map(|c| (c.kind, c.argv.join(" "))).collect())
    }

    fn run(&self, workspace: &str, kind: Kind) -> Result<RunOutput, String> {
        let Some(cmd) = self.read(workspace)?.into_iter().find(|c| c.kind == kind) else {
            self.line("runner.refused", &format!("{workspace} {}", kind.name()));
            return Err(format!("This project has no {} command. Add \"commands\": {{\"{}\": \"...\"}} to .iyakki/project.json in the workspace.", kind.name(), kind.name()));
        };
        if !self.approver.approve(&self.user, workspace, kind, &cmd.argv.join(" ")) {
            self.line("runner.denied", &format!("{workspace} {}", kind.name()));
            return Err("The run was not approved, so nothing was started.".into());
        }
        let out = self.exec.run(&cmd.argv, workspace)?;
        self.line(&format!("runner.{}", kind.name()), &format!("{workspace} {}", if out.code == 0 { "passed" } else { "failed" }));
        Ok(RunOutput { code: out.code, text: bounded(out.text) })
    }
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
