//! The System tile's "My processes" over the UI socket (KI-1097 `proc_owner`): the programs started for a person, and asking one of them to stop.
//! Before this file the program's facade answered the quiet default: the list was always empty and a stop said the feature was unavailable.
//! The object is `CoreProcOwner`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Whose: the account signed in on the connection. The `who` and `admin` the screen passes are dropped. Everyone's programs are listed
//!   (and may be stopped) only when THAT account's policy may manage settings, as for the chat tool.
//! * The machine is the core's own `/proc`: the screen names no folder.
//! * Who may ask at all: an account that has the System tile (the chat tool's own rule).
//! * The only thing the screen sends is a process number and `hard`. The core reads the machine again and refuses a number that is not in
//!   the account's own list (or is process 1 or IYAKKI itself): the check is the core's, never the screen's.
//! * Command lines are redacted by the core BEFORE they cross the socket: `wire` applies the shared `sysprocs::redact`; the program's own
//!   `sysprocs_redact` (which may answer nothing over the socket) is not relied on.
//! * The audit names the event, the account and the number, like the chat path does; no command line.
//! * `as_user` (a closure that runs in the program) is not served: the claims are made by the core's own programs.
//! * Nothing is answered as a bare `Option`: a missing byte count is a list of zero or one.

use std::sync::Arc;

use iyakki_agent_api::{OwnedProc, ProcOwnerFacet};
use iyakki_core_api::sysinfo::{DiskUse, NetUse, Proc, SysRoots};
use iyakki_sec::policy::App;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreProcOwner";

/// The core's end: the real facet as the root object `CoreProcOwner`.
pub(crate) fn serve_proc_owner_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_proc_owner" => ServedParts::need(&root.parts.proc_owner, "process list").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(ProcOwnerObj { facet }))))),
        _ => return None,
    })
}

/// One process of the list as it crosses the socket.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WireProc {
    pub pid: u32,
    pub ppid: u32,
    pub uid: u32,
    pub user: String,
    pub name: String,
    pub cmd: String,
    pub state: char,
    pub threads: u32,
    pub ticks: u64,
    pub rss: u64,
    pub start_ticks: u64,
    pub cgroup: String,
    pub owner: String,
    pub what: String,
    pub connections: u32,
    pub listening: u32,
    pub udp: u32,
    /// Received and sent bytes of its own network namespace: a list of zero or one.
    pub bytes: Vec<(u64, u64)>,
    pub read_bytes: u64,
    pub write_bytes: u64,
}

/// The row as it crosses the socket: the command line and the claim's text are redacted here, in the core, never sent raw.
pub fn wire(o: &OwnedProc) -> WireProc {
    let redact = iyakki_shared::sysprocs::redact;
    let p = &o.proc;
    WireProc {
        pid: p.pid,
        ppid: p.ppid,
        uid: p.uid,
        user: p.user.clone(),
        name: p.name.clone(),
        cmd: redact(&p.cmd),
        state: p.state,
        threads: p.threads,
        ticks: p.ticks,
        rss: p.rss,
        start_ticks: p.start_ticks,
        cgroup: p.cgroup.clone(),
        owner: o.owner.clone(),
        what: redact(&o.what),
        connections: o.net.connections,
        listening: o.net.listening,
        udp: o.net.udp,
        bytes: o.net.bytes.into_iter().collect(),
        read_bytes: o.disk.read_bytes,
        write_bytes: o.disk.write_bytes,
    }
}

pub fn unwire(w: WireProc) -> OwnedProc {
    OwnedProc {
        proc: Proc { pid: w.pid, ppid: w.ppid, uid: w.uid, user: w.user, name: w.name, cmd: w.cmd, state: w.state, threads: w.threads, ticks: w.ticks, rss: w.rss, start_ticks: w.start_ticks, cgroup: w.cgroup },
        owner: w.owner,
        what: w.what,
        net: NetUse { connections: w.connections, listening: w.listening, udp: w.udp, bytes: w.bytes.first().copied() },
        disk: DiskUse { read_bytes: w.read_bytes, write_bytes: w.write_bytes },
    }
}

struct ProcOwnerObj {
    facet: Arc<dyn ProcOwnerFacet>,
}

impl ProcOwnerObj {
    /// The account of the connection and whether ITS policy may see everyone's programs.
    fn who(reg: &Registry<'_>) -> Result<(String, bool), String> {
        let me = acting(reg)?;
        let policy = reg.policy_of(&me)?;
        if !policy.allows_app(App::System) {
            return Err("your account does not have the System tile".into());
        }
        Ok((me, policy.manage_settings))
    }
}

impl Served for ProcOwnerObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "mine" => {
                let (me, admin) = Self::who(reg)?;
                let rows: Vec<WireProc> = self.facet.mine(&SysRoots::real(), &me, admin).iter().map(wire).collect();
                ser(&rows)
            }
            "stop" => {
                let (pid, hard): (u32, bool) = de(a)?;
                let (me, admin) = Self::who(reg)?;
                if let Some(f) = reg.side().audit {
                    f(if hard { "system.kill" } else { "system.stop" }, &format!("{pid} ({me} via the UI program)"));
                }
                ser(&self.facet.stop(&SysRoots::real(), &me, admin, pid, hard)?)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The process facet as the program has it: the list and the stop come from the core; the name, the rights and the folder it passes are dropped.
pub struct RemoteProcOwner {
    rpc: Rpc,
    obj: u64,
}

impl RemoteProcOwner {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteProcOwner>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_proc_owner", json!([]))?;
        Ok(Arc::new(RemoteProcOwner { rpc: rpc.clone(), obj }))
    }
}

impl ProcOwnerFacet for RemoteProcOwner {
    fn mine(&self, _roots: &SysRoots, _who: &str, _admin: bool) -> Vec<OwnedProc> {
        // the core did not answer: an empty list, never a made-up one
        self.rpc.call::<Vec<WireProc>>(IFACE, self.obj, "mine", json!([])).map(|v| v.into_iter().map(unwire).collect()).unwrap_or_default()
    }

    fn stop(&self, _roots: &SysRoots, _who: &str, _admin: bool, pid: u32, hard: bool) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "stop", json!([pid, hard]))
    }
}

/// What the program has when the core gives no process object: an empty list, and a stop is refused with the core's reason.
pub struct RefusingProcOwner(pub String);

impl ProcOwnerFacet for RefusingProcOwner {
    fn stop(&self, _roots: &SysRoots, _who: &str, _admin: bool, _pid: u32, _hard: bool) -> Result<String, String> {
        Err(self.0.clone())
    }
}
