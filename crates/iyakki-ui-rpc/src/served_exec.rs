//! Starting programs over the UI socket (KI-1106, KI-1097 `exec`): the AI IDE's workspace terminal, the Git, cluster and chat-link pages run
//! programs through the facade's `exec()`. Before this file the UI program answered "unavailable: this core does not serve this call, exit 126"
//! to every command. The object is `CoreExec`, one per connection, served by the core: THE PROGRAM NEVER STARTS A PROCESS ITSELF.
//!
//! The rules, kept in this one file (the screen's own checks are not trusted):
//! * Who: every call acts for the account signed in on the connection; nobody signed in is refused.
//! * Rights: running a program needs the FULL terminal level of the account's policy (the level the Terminal app shows for "any program").
//!   A smaller level is refused in words; the check reads the core's accounts, never a word of the screen.
//! * Folder: the working folder (and the folder of `git_init`) must be inside what the account may WRITE (the core's file rules), so a command
//!   cannot start in the core's own folders or in another account's home.
//! * Environment: names are plain identifiers, at most 32 entries, values without NUL; the names that load code into a program
//!   (`LD_*`, `DYLD_*`, `BASH_ENV`, `ENV`) are refused. The program's own environment is cut down by the runner as before.
//! * Limits: at most 64 arguments of 4096 characters, no NUL; time 1 to 3600 seconds; output at most 4 MiB.
//! * Audit: `exec.run` with the account, the program NAME (the last part of the path) and the exit code; never an argument, a path or output.
//! * Not carried: the live output sink of a running program does not cross the socket; the program gets the whole answer when it ends.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use iyakki_agent_api::{ExecFacet, ServicesHandle};
use iyakki_shared::wsexec::{Out, Runner, Sink};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreExec";
const MAX_ARGS: usize = 64;
const MAX_ARG_LEN: usize = 4096;
const MAX_ENV: usize = 32;
const MAX_SECONDS: u64 = 3600;
const MAX_CAP: usize = 4 * 1024 * 1024;
const NEEDS_FULL: &str = "running programs needs a full terminal: ask an administrator to give this account the full terminal level";

/// The core's end: the real facet as the root object `CoreExec`.
pub(crate) fn serve_exec_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_exec" => ServedParts::need(&root.parts.exec, "program runner").and_then(|facet| {
            let svc = root.svc.clone();
            let scope = root.parts.file_scope.clone();
            ser(&reg.add(Obj::Served(Arc::new(ExecObj { facet, svc, scope }))))
        }),
        _ => return None,
    })
}

/// An environment name the screen may send.
fn env_name_ok(n: &str) -> bool {
    let mut c = n.chars();
    let first = c.next().is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_');
    first && n.len() <= 64 && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_') && !n.starts_with("LD_") && !n.starts_with("DYLD_") && n != "BASH_ENV" && n != "ENV"
}

fn check_args(argv: &[String]) -> Result<(), String> {
    if argv.is_empty() || argv[0].is_empty() {
        return Err("which program? the command line is empty".into());
    }
    if argv.len() > MAX_ARGS || argv.iter().any(|a| a.len() > MAX_ARG_LEN || a.contains('\0')) {
        return Err(format!("at most {MAX_ARGS} arguments of {MAX_ARG_LEN} characters, none with a NUL"));
    }
    Ok(())
}

fn check_env(env: &[(String, String)]) -> Result<(), String> {
    if env.len() > MAX_ENV {
        return Err(format!("at most {MAX_ENV} environment entries"));
    }
    for (k, v) in env {
        if !env_name_ok(k) {
            return Err("an environment name is a plain identifier and cannot load code into a program (LD_*, DYLD_*, BASH_ENV, ENV)".into());
        }
        if v.len() > MAX_ARG_LEN || v.contains('\0') {
            return Err("an environment value is at most 4096 characters, without a NUL".into());
        }
    }
    Ok(())
}

/// The program's name for the audit: the last part of the path.
fn program_name(argv: &[String]) -> String {
    argv.first().and_then(|p| p.rsplit('/').next()).unwrap_or("").chars().take(64).collect()
}

struct ExecObj {
    facet: Arc<dyn ExecFacet>,
    svc: Arc<dyn ServicesHandle>,
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
}

impl ExecObj {
    /// The folder, checked against what the account may write in the core's file rules.
    fn folder(&self, reg: &Registry<'_>, me: &str, text: &str) -> Result<PathBuf, String> {
        let p = Path::new(text);
        if !p.is_absolute() || text.contains('\0') || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return Err("the folder is a full path without `..`".into());
        }
        let scope = ServedParts::need(&self.scope, "file rules")?;
        let policy = reg.policy_of(me)?;
        scope.check_write(&policy, me, p)?;
        Ok(p.to_path_buf())
    }

    fn full_terminal(reg: &Registry<'_>, me: &str) -> Result<(), String> {
        if reg.policy_of(me)?.cli == iyakki_sec::policy::CliLevel::Full {
            Ok(())
        } else {
            Err(NEEDS_FULL.into())
        }
    }

    fn audit(reg: &Registry<'_>, who: &str, what: &str) {
        if let Some(f) = reg.side().audit {
            f("exec.run", &format!("{who} via the UI program: {what}"));
        }
    }
}

impl Served for ExecObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let _ = &self.svc;
        match method {
            "run" => {
                let me = acting(reg)?;
                Self::full_terminal(reg, &me)?;
                let (cwd, argv, env, secs, cap): (String, Vec<String>, Vec<(String, String)>, u64, usize) = de(a)?;
                check_args(&argv)?;
                check_env(&env)?;
                let cwd = self.folder(reg, &me, &cwd)?;
                let out = self.facet.run_argv(&cwd, &argv, &env, Duration::from_secs(secs.clamp(1, MAX_SECONDS)), cap.clamp(1, MAX_CAP));
                Self::audit(reg, &me, &format!("{} ended with {}", program_name(&argv), out.code.map(|c| c.to_string()).unwrap_or_else(|| "no code".into())));
                ser(&out)
            }
            "has" => {
                acting(reg)?;
                let (name,): (String,) = de(a)?;
                if name.is_empty() || name.len() > 128 || name.contains('/') || name.contains('\0') {
                    return ser(&false);
                }
                ser(&self.facet.on_path(&name))
            }
            "guard" => {
                acting(reg)?;
                let (program, args): (String, Vec<String>) = de(a)?;
                if program.is_empty() || program.len() > 128 || program.contains('\0') {
                    return Err("which program? give its name".into());
                }
                let mut line = vec![program.clone()];
                line.extend(args.iter().cloned());
                check_args(&line)?;
                ser(&self.facet.cluster_guard(&program, &args))
            }
            "git_init" => {
                let me = acting(reg)?;
                Self::full_terminal(reg, &me)?;
                let (dir,): (String,) = de(a)?;
                let dir = self.folder(reg, &me, &dir)?;
                let r = self.facet.git_init(&dir);
                Self::audit(reg, &me, if r.is_ok() { "git init done" } else { "git init refused" });
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The runner the program's pages hold: every run is the core's.
struct RemoteRunner {
    rpc: Rpc,
    obj: u64,
}

impl Runner for RemoteRunner {
    fn run(&self, cwd: &Path, argv: &[String], env: &[(String, String)], timeout: Duration, cap: usize, sink: Option<Sink>) -> Out {
        let out = self.rpc.call::<Out>(IFACE, self.obj, "run", json!([cwd.display().to_string(), argv, env, timeout.as_secs().max(1), cap])).unwrap_or_else(|why| Out { code: Some(126), stderr: why, ..Out::default() });
        // the output comes whole when the program ends: a live view gets it at once
        if let Some(s) = sink {
            s.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_str(&out.combined());
        }
        out
    }

    fn has(&self, program: &str) -> bool {
        self.rpc.call::<bool>(IFACE, self.obj, "has", json!([program])).unwrap_or(false)
    }
}

/// The exec facet as the program has it: asks the core for everything.
pub struct RemoteExec {
    rpc: Rpc,
    obj: u64,
}

impl RemoteExec {
    /// Ask the core for its runner object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteExec>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_exec", json!([]))?;
        Ok(Arc::new(RemoteExec { rpc: rpc.clone(), obj }))
    }
}

impl ExecFacet for RemoteExec {
    fn system(&self) -> Arc<dyn Runner> {
        Arc::new(RemoteRunner { rpc: self.rpc.clone(), obj: self.obj })
    }

    fn run_argv(&self, cwd: &Path, argv: &[String], env: &[(String, String)], timeout: Duration, cap: usize) -> Out {
        RemoteRunner { rpc: self.rpc.clone(), obj: self.obj }.run(cwd, argv, env, timeout, cap, None)
    }

    fn on_path(&self, name: &str) -> bool {
        self.rpc.call::<bool>(IFACE, self.obj, "has", json!([name])).unwrap_or(false)
    }

    fn git_init(&self, dir: &Path) -> Result<(), String> {
        self.rpc.call::<Result<(), String>>(IFACE, self.obj, "git_init", json!([dir.display().to_string()]))?
    }

    fn cluster_guard(&self, program: &str, args: &[String]) -> Result<(), String> {
        self.rpc.call::<Result<(), String>>(IFACE, self.obj, "guard", json!([program, args]))?
    }
}

/// What the program has when the core gives no runner: every command ends with the core's reason (exit 126, as a program that cannot start).
pub struct RefusingExec(pub String);

impl ExecFacet for RefusingExec {
    fn system(&self) -> Arc<dyn Runner> {
        Arc::new(RefusingRunner(self.0.clone()))
    }
    fn run_argv(&self, _cwd: &Path, _argv: &[String], _env: &[(String, String)], _timeout: Duration, _cap: usize) -> Out {
        Out { code: Some(126), stderr: self.0.clone(), ..Out::default() }
    }
    fn git_init(&self, _dir: &Path) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn cluster_guard(&self, _program: &str, _args: &[String]) -> Result<(), String> {
        Err(self.0.clone())
    }
}

struct RefusingRunner(String);

impl Runner for RefusingRunner {
    fn run(&self, _cwd: &Path, _argv: &[String], _env: &[(String, String)], _timeout: Duration, _cap: usize, _sink: Option<Sink>) -> Out {
        Out { code: Some(126), stderr: self.0.clone(), ..Out::default() }
    }
    fn has(&self, _program: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_names_that_load_code_are_refused_and_plain_ones_pass() {
        assert!(env_name_ok("HOME") && env_name_ok("GIT_SSH_COMMAND") && env_name_ok("_x1"));
        for bad in ["LD_PRELOAD", "LD_LIBRARY_PATH", "DYLD_INSERT_LIBRARIES", "BASH_ENV", "ENV", "", "1A", "A-B", "A B", "A=B"] {
            assert!(!env_name_ok(bad), "{bad}");
        }
    }

    #[test]
    fn a_command_line_has_a_program_a_limited_number_of_arguments_and_no_nul() {
        assert!(check_args(&["git".into(), "status".into()]).is_ok());
        assert!(check_args(&[]).is_err());
        assert!(check_args(&["".into()]).is_err());
        assert!(check_args(&vec!["a".to_string(); MAX_ARGS + 1]).is_err());
        assert!(check_args(&["a".into(), "b\0c".into()]).is_err());
        assert!(check_args(&["a".into(), "x".repeat(MAX_ARG_LEN + 1)]).is_err());
    }

    #[test]
    fn the_audit_names_the_program_and_never_a_path_or_an_argument() {
        assert_eq!(program_name(&["/usr/bin/git".into(), "clone".into(), "secret-url".into()]), "git");
        assert_eq!(program_name(&["ls".into()]), "ls");
        assert!(!program_name(&["/a/b/c".into(), "token".into()]).contains("token"));
    }
}
