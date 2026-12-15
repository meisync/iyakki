//! The board runner over the UI socket (F-SDK-6201, decision D-1202-5, the strict form): a BOARD with no AI IDE runs the project's `test` and `coverage`
//! command. The object is `CoreRunner`, one per connection, served by the core. The rules are the narrow ones of `iyakki_core_api::runner` (read that file first);
//! this file adds what only the core can: who, where, the yes and the real program.
//!
//! * Who: every call acts for the account signed in on the connection; nobody signed in is refused in words.
//! * Rights: the FULL terminal level of the account's policy (as `CoreExec`) AND write scope over the workspace folder (a run may write there). Stricter than the
//!   plan asked (the plan was silent about the level): a person who may not start any program may not start one through a board either.
//! * What: the screen sends a workspace word (an id or a name the core gave) and the word `test` or `coverage`. It never sends a command, an argument, a folder or an
//!   environment. The core reads `commands.test` / `commands.coverage` of `<workspace>/.iyakki/project.json` itself (a link in the way is not followed, the file is
//!   at most 64 KiB), plain words only, and starts the program with no shell and an EMPTY environment of its own (the runner cuts it down as for `CoreExec`).
//! * The yes: two calls. `plan` returns the exact line and a one-time token kept in the core (this connection, this workspace, this kind, 120 seconds). The screen
//!   shows the line on a card; only the person's yes makes it call `run` with the token AND the line it showed. A changed config (another line), a used,
//!   foreign or late token starts nothing. The token is spent by the first `run`, yes or refusal. A no is `deny`, which only spends the token and audits it.
//! * Audit: by name, written by `AuditedRunner` (`runner.test` / `runner.coverage` with `passed` or `failed`, `runner.denied`, `runner.refused`), never the line or
//!   the output; the line of the audit says "via the UI program".
//! * Output: the last 64 KiB, the cut said.
//!
//! How to remove: delete this file, its `mod` and `pub use` lines in `lib.rs`, the chain entry in `served_person.rs`, `resolve_workspace` stays (the helpers use it).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{ExecFacet, ServicesHandle};
use iyakki_core_api::runner::{Approver, AuditedRunner, Exec, Kind, ProjectConfig, RunOutput, RunnerFacet};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_helpers_b4::resolve_workspace;
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreRunner";
/// How long a plan may wait for the person's yes.
const TOKEN_SECONDS: u64 = 120;
/// The longest a started command may run.
const RUN_SECONDS: u64 = 1800;
/// What the runner reads before the facet cuts it to 64 KiB.
const READ_CAP: usize = 1024 * 1024;
/// The config file is read only up to this many bytes.
const CONFIG_CAP: u64 = 64 * 1024;
/// At most this many plans wait at once on a connection.
const MAX_PENDING: usize = 8;
const NEEDS_FULL: &str = "running a project's command needs a full terminal: ask an administrator to give this account the full terminal level";

/// The core's end: the real runner as the root object `CoreRunner`.
pub(crate) fn serve_runner_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_runner" => ServedParts::need(&root.parts.exec, "program runner").and_then(|exec| ser(&reg.add(Obj::Served(Arc::new(RunnerObj { exec, svc: root.svc.clone(), scope: root.parts.file_scope.clone(), pending: Mutex::new(Pending::default()) }))))),
        _ => return None,
    })
}

/// What a plan waits for: who, which workspace (as the screen named it), which kind, the line shown and when it ends.
struct Plan {
    user: String,
    workspace: String,
    kind: Kind,
    line: String,
    ends: Instant,
}

/// The one-time tokens of a connection. A token is spent by the first call that names it.
#[derive(Default)]
struct Pending {
    next: u64,
    plans: HashMap<String, Plan>,
}

impl Pending {
    fn add(&mut self, user: &str, workspace: &str, kind: Kind, line: &str, now: Instant) -> Result<String, String> {
        self.plans.retain(|_, p| p.ends > now);
        if self.plans.len() >= MAX_PENDING {
            return Err("too many runs are waiting for an answer: answer or wait a little".into());
        }
        self.next += 1;
        // The token is only a handle inside this connection's own object, so a counter is enough; the checks below do the work.
        let token = format!("run-{}-{}", self.next, now.elapsed().subsec_nanos());
        self.plans.insert(token.clone(), Plan { user: user.into(), workspace: workspace.into(), kind, line: line.into(), ends: now + Duration::from_secs(TOKEN_SECONDS) });
        Ok(token)
    }

    /// Spend a token. Ok only when it is there, not late, and was made for this account, workspace, kind and line.
    fn take(&mut self, token: &str, user: &str, workspace: &str, kind: Kind, line: &str, now: Instant) -> Result<(), String> {
        let Some(p) = self.plans.remove(token) else { return Err("that run was not asked for, or was already answered: ask again".into()) };
        if p.ends <= now {
            return Err("the question has timed out: ask again".into());
        }
        if p.user != user || p.workspace != workspace || p.kind != kind {
            return Err("that answer is not for this run".into());
        }
        if p.line != line {
            return Err("the project's command changed since you were asked: ask again".into());
        }
        Ok(())
    }
}

/// The config of one workspace folder the core already resolved. A link in the way is not followed and the file is bounded.
struct FolderConfig(PathBuf);

impl ProjectConfig for FolderConfig {
    fn project_json(&self, _workspace: &str) -> Result<String, String> {
        use std::io::Read;
        let file = self.0.join(".iyakki").join("project.json");
        let none = || "This workspace has no .iyakki/project.json, so there is no command to run.".to_string();
        let meta = std::fs::symlink_metadata(&file).map_err(|_| none())?;
        if !meta.is_file() {
            return Err(none());
        }
        let mut text = String::new();
        std::fs::File::open(&file).map_err(|_| none())?.take(CONFIG_CAP + 1).read_to_string(&mut text).map_err(|_| ".iyakki/project.json cannot be read as text".to_string())?;
        if text.len() as u64 > CONFIG_CAP {
            return Err(".iyakki/project.json is too big (at most 64 KiB)".into());
        }
        Ok(text)
    }
}

/// Starts the argument list in the resolved folder through the core's own runner: no shell, no environment from the screen.
struct FolderExec {
    exec: Arc<dyn ExecFacet>,
    cwd: PathBuf,
}

impl Exec for FolderExec {
    fn run(&self, argv: &[String], _workspace: &str) -> Result<RunOutput, String> {
        let out = self.exec.run_argv(&self.cwd, argv, &[], Duration::from_secs(RUN_SECONDS), READ_CAP);
        if out.missing {
            return Err("the program of the project's command is not installed on this machine".into());
        }
        let mut text = out.combined();
        if out.timed_out {
            text.push_str("\n[stopped: the run took longer than 30 minutes]");
        }
        Ok(RunOutput { code: out.code.unwrap_or(-1), text })
    }
}

/// The yes of the person, already checked against the token by the caller.
struct Yes;

impl Approver for Yes {
    fn approve(&self, _user: &str, _workspace: &str, _kind: Kind, _line: &str) -> bool {
        true
    }
}

/// A no from the person: nothing is asked of anybody, `AuditedRunner` only writes the denied line.
struct No;

impl Approver for No {
    fn approve(&self, _user: &str, _workspace: &str, _kind: Kind, _line: &str) -> bool {
        false
    }
}

struct RunnerObj {
    exec: Arc<dyn ExecFacet>,
    svc: Arc<dyn ServicesHandle>,
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
    pending: Mutex<Pending>,
}

/// What `plan` answers: the exact line to show and the token to give back with the yes.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct WirePlan {
    pub line: String,
    pub token: String,
}

/// What `run` answers.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct WireRun {
    pub code: i32,
    pub text: String,
}

impl RunnerObj {
    fn full_terminal(reg: &Registry<'_>, me: &str) -> Result<(), String> {
        if reg.policy_of(me)?.cli == iyakki_sec::policy::CliLevel::Full {
            Ok(())
        } else {
            Err(NEEDS_FULL.into())
        }
    }

    fn kind(word: &str) -> Result<Kind, String> {
        Kind::parse(word).ok_or_else(|| "a board can run only `test` or `coverage`".to_string())
    }

    /// The facet for one call: the account, the folder the core resolved, the answer the person gave, and the audit lines it wrote (names only), to be
    /// handed to the core's audit log after the call with [`RunnerObj::flush`].
    fn runner(&self, me: &str, cwd: PathBuf, approver: Arc<dyn Approver>) -> (AuditedRunner, Lines) {
        let lines: Lines = Arc::default();
        let into = lines.clone();
        let sink: iyakki_core_api::runner::AuditSink = Arc::new(move |who, action, subject| into.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((action.to_string(), format!("{who} via the UI program: {subject}"))));
        (AuditedRunner::new(me, Arc::new(FolderConfig(cwd.clone())), approver, Arc::new(FolderExec { exec: self.exec.clone(), cwd }), sink), lines)
    }

    /// Write what the runner audited to the core's audit log.
    fn flush(reg: &Registry<'_>, lines: &Lines) {
        if let Some(f) = reg.side().audit {
            for (event, what) in lines.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain(..) {
                f(&event, &what);
            }
        }
    }
}

/// The audit lines a runner wrote during one call: `(event, text)`.
type Lines = Arc<Mutex<Vec<(String, String)>>>;

impl Served for RunnerObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = acting(reg)?;
        match method {
            "commands" => {
                let (ws,): (String,) = de(a)?;
                Self::full_terminal(reg, &me)?;
                let (root, name) = resolve_workspace(&*self.svc, &self.scope, &me, reg, &ws, true)?;
                let (r, _) = self.runner(&me, root, Arc::new(No));
                let list = r.commands(&name)?;
                ser(&list.into_iter().map(|(k, l)| (k.name().to_string(), l)).collect::<Vec<_>>())
            }
            "plan" => {
                let (ws, kind): (String, String) = de(a)?;
                let kind = Self::kind(&kind)?;
                Self::full_terminal(reg, &me)?;
                let (root, name) = resolve_workspace(&*self.svc, &self.scope, &me, reg, &ws, true)?;
                let (r, _) = self.runner(&me, root, Arc::new(No));
                let line = r.commands(&name)?.into_iter().find(|(k, _)| *k == kind).map(|(_, l)| l).ok_or_else(|| format!("This project has no {} command. Add \"commands\": {{\"{}\": \"...\"}} to .iyakki/project.json in the workspace.", kind.name(), kind.name()))?;
                let token = self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner).add(&me, &ws, kind, &line, Instant::now())?;
                ser(&WirePlan { line, token })
            }
            "run" | "deny" => {
                let (ws, kind, token, line): (String, String, String, String) = de(a)?;
                let kind = Self::kind(&kind)?;
                Self::full_terminal(reg, &me)?;
                self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take(&token, &me, &ws, kind, &line, Instant::now())?;
                let (root, name) = resolve_workspace(&*self.svc, &self.scope, &me, reg, &ws, true)?;
                let approver: Arc<dyn Approver> = if method == "run" { Arc::new(Yes) } else { Arc::new(No) };
                let (r, lines) = self.runner(&me, root, approver);
                let out = r.run(&name, kind);
                Self::flush(reg, &lines);
                let out = out?;
                ser(&WireRun { code: out.code, text: out.text })
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The board's end of the runner: everything is the core's. No call here starts a program.
pub struct RemoteBoardRunner {
    rpc: Rpc,
    obj: u64,
}

impl RemoteBoardRunner {
    /// Ask the core for its runner object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<RemoteBoardRunner, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_runner", json!([]))?;
        Ok(RemoteBoardRunner { rpc: rpc.clone(), obj })
    }

    /// The commands the workspace's config offers: `(kind, the line the card will show)`.
    pub fn commands(&self, workspace: &str) -> Result<Vec<(String, String)>, String> {
        self.rpc.call::<Vec<(String, String)>>(IFACE, self.obj, "commands", json!([workspace]))
    }

    /// Ask to run `kind` (`test` or `coverage`): the exact line to put on the card and the token for the answer.
    pub fn plan(&self, workspace: &str, kind: &str) -> Result<WirePlan, String> {
        self.rpc.call::<WirePlan>(IFACE, self.obj, "plan", json!([workspace, kind]))
    }

    /// The person said yes to `line`: run it. The bounded output comes whole.
    pub fn run(&self, workspace: &str, kind: &str, plan: &WirePlan) -> Result<WireRun, String> {
        self.rpc.call::<WireRun>(IFACE, self.obj, "run", json!([workspace, kind, plan.token, plan.line]))
    }

    /// The person said no: nothing starts; the refusal is audited.
    pub fn deny(&self, workspace: &str, kind: &str, plan: &WirePlan) -> Result<(), String> {
        match self.rpc.call::<WireRun>(IFACE, self.obj, "deny", json!([workspace, kind, plan.token, plan.line])) {
            Ok(_) => Err("the core ran it after a no".into()),
            Err(e) if e.contains("not approved") => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
#[path = "served_runner_tests.rs"]
mod tests;
