//! The AI IDE's workspace lock over the UI socket (KI-1097 `workspace_locks`). Before this file the program's facade answered the quiet default
//! (`Mine`, every refresh true): two windows or sessions edited one folder unaware. The object is `CoreWorkspaceLocks`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: the lock is of the account signed in on the connection. The `user` the screen sends is ignored; nobody signed in is refused.
//! * Folder: the root must be a full path without `..` or NUL and not `/`, and inside what the account may WRITE (the core's file rules), so a
//!   lock file is never written in the core's own folders or in another account's home.
//! * Audit: `workspace.lock` / `workspace.takeover` with the account only; never a folder or a session id.
//! * A refusal is never `Mine`: the program gets `Held` with the core's reason in the host field, `refresh` says false, `live` says none.

use std::path::Path;
use std::sync::{Arc, Mutex};

use iyakki_agent_api::WorkspaceLocks;
use iyakki_shared::workspace::{LockInfo, LockState};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreWorkspaceLocks";

/// The core's end: the real facet as the root object `CoreWorkspaceLocks`.
pub(crate) fn serve_workspace_locks_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_workspace_locks" => ServedParts::need(&root.parts.workspace_locks, "workspace locks").and_then(|facet| {
            let scope = root.parts.file_scope.clone();
            ser(&reg.add(Obj::Served(Arc::new(WorkspaceLocksObj { facet, scope, taken: Mutex::new(Vec::new()) }))))
        }),
        _ => return None,
    })
}

/// The pure check of a workspace folder the screen names; the account's rights are checked by the core's file rules.
pub fn root_ok(p: &Path) -> Result<(), String> {
    let s = p.as_os_str().to_string_lossy();
    if s.is_empty() || s.contains('\0') || !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("the workspace is an absolute folder path without `..`".into());
    }
    if p.parent().is_none() {
        return Err("the whole filesystem cannot be a workspace: give an absolute folder path inside your own folders".into());
    }
    Ok(())
}

/// The session word the screen names: at most 128 characters, no control characters.
pub fn session_ok(s: &str) -> Result<(), String> {
    if s.is_empty() || s.chars().count() > 128 || s.chars().any(char::is_control) {
        return Err("the session is a word of at most 128 characters without control characters".into());
    }
    Ok(())
}

/// The clock is the core's: the time the screen sends is dropped.
fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

struct WorkspaceLocksObj {
    facet: Arc<dyn WorkspaceLocks>,
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
    /// The locks this connection took: given back when the connection ends (the screen program closed, crashed or restarted), so a restart
    /// does not leave every workspace "open elsewhere" until the lock times out.
    taken: Mutex<Vec<(std::path::PathBuf, String)>>,
}

impl Drop for WorkspaceLocksObj {
    fn drop(&mut self) {
        for (root, session) in self.taken.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner).drain(..) {
            self.facet.release(&root, &session);
        }
    }
}

impl WorkspaceLocksObj {
    /// The account of the connection and the folder, checked against what the account may write.
    fn checked(&self, reg: &Registry<'_>, root: &str) -> Result<(String, std::path::PathBuf), String> {
        let me = acting(reg)?;
        let p = Path::new(root);
        root_ok(p)?;
        let scope = ServedParts::need(&self.scope, "file rules")?;
        let policy = reg.policy_of(&me)?;
        scope.check_write(&policy, &me, p)?;
        Ok((me, p.to_path_buf()))
    }

    fn remember(&self, root: &Path, session: &str) {
        let mut t = self.taken.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !t.iter().any(|(r, s)| r == root && s == session) {
            t.push((root.to_path_buf(), session.to_string()));
        }
    }

    fn audit(reg: &Registry<'_>, event: &str, who: &str) {
        if let Some(f) = reg.side().audit {
            f(event, &format!("{who} via the UI program"));
        }
    }
}

impl Served for WorkspaceLocksObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "acquire" => {
                let (root, session, _screen_time): (String, String, u64) = de(a)?;
                let (me, p) = self.checked(reg, &root)?;
                session_ok(&session)?;
                // a list of zero (mine) or one (held by): a bare `None` would be JSON null, which the socket answers as "neither a result nor an error"
                let held: Vec<LockInfo> = match self.facet.acquire(&p, &me, &session, unix_now()) {
                    LockState::Mine => vec![],
                    LockState::Held(l) => vec![l],
                };
                if held.is_empty() {
                    self.remember(&p, &session);
                }
                Self::audit(reg, "workspace.lock", &me);
                ser(&held)
            }
            "refresh" => {
                let (root, session, _screen_time): (String, String, u64) = de(a)?;
                let (me, p) = self.checked(reg, &root)?;
                session_ok(&session)?;
                ser(&self.facet.refresh(&p, &me, &session, unix_now()))
            }
            "take_over" => {
                let (root, session, _screen_time): (String, String, u64) = de(a)?;
                let (me, p) = self.checked(reg, &root)?;
                session_ok(&session)?;
                self.facet.take_over(&p, &me, &session, unix_now());
                self.remember(&p, &session);
                Self::audit(reg, "workspace.takeover", &me);
                ser(&true)
            }
            "release" => {
                let (root, session): (String, String) = de(a)?;
                let (me, p) = self.checked(reg, &root)?;
                session_ok(&session)?;
                self.facet.release(&p, &session);
                self.taken.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(r, s)| !(r == &p && s == &session));
                Self::audit(reg, "workspace.unlock", &me);
                ser(&true)
            }
            "live" => {
                let (root, _screen_time): (String, u64) = de(a)?;
                let (_, p) = self.checked(reg, &root)?;
                ser(&self.facet.live(&p, unix_now()).into_iter().collect::<Vec<LockInfo>>())
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The refusal as a lock state: never `Mine`. The core's reason is in the host field, where the IDE names the holder.
fn refused(why: &str, now: u64) -> LockState {
    LockState::Held(LockInfo { user: "the core".into(), session: String::new(), pid: 0, host: why.chars().take(200).collect(), time: now, opened: 0, epoch: String::new() })
}

/// The lock facet as the program has it: asks the core for everything.
pub struct RemoteWorkspaceLocks {
    rpc: Rpc,
    obj: u64,
}

impl RemoteWorkspaceLocks {
    /// Ask the core for its lock object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteWorkspaceLocks>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_workspace_locks", json!([]))?;
        Ok(Arc::new(RemoteWorkspaceLocks { rpc: rpc.clone(), obj }))
    }
}

impl WorkspaceLocks for RemoteWorkspaceLocks {
    fn acquire(&self, root: &Path, _user: &str, session: &str, now: u64) -> LockState {
        match self.rpc.call::<Vec<LockInfo>>(IFACE, self.obj, "acquire", json!([root.display().to_string(), session, now])) {
            Ok(held) => match held.into_iter().next() {
                None => LockState::Mine,
                Some(l) => LockState::Held(l),
            },
            Err(why) => refused(&why, now),
        }
    }

    fn refresh(&self, root: &Path, _user: &str, session: &str, now: u64) -> bool {
        self.rpc.call::<bool>(IFACE, self.obj, "refresh", json!([root.display().to_string(), session, now])).unwrap_or(false)
    }

    fn take_over(&self, root: &Path, _user: &str, session: &str, now: u64) {
        let _ = self.rpc.call::<bool>(IFACE, self.obj, "take_over", json!([root.display().to_string(), session, now]));
    }

    fn release(&self, root: &Path, session: &str) {
        let _ = self.rpc.call::<bool>(IFACE, self.obj, "release", json!([root.display().to_string(), session]));
    }

    fn live(&self, root: &Path, now: u64) -> Option<LockInfo> {
        self.rpc.call::<Vec<LockInfo>>(IFACE, self.obj, "live", json!([root.display().to_string(), now])).ok().and_then(|v| v.into_iter().next())
    }
}

/// What the program has when the core gives no lock object: never `Mine`, the reason is shown as the holder.
pub struct RefusingWorkspaceLocks(pub String);

impl WorkspaceLocks for RefusingWorkspaceLocks {
    fn acquire(&self, _root: &Path, _user: &str, _session: &str, now: u64) -> LockState {
        refused(&self.0, now)
    }
    fn refresh(&self, _root: &Path, _user: &str, _session: &str, _now: u64) -> bool {
        false
    }
}
