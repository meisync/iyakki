//! `ExtAgentFacet::start` over the UI socket, served by hand (KI-8027; listed in `dist/split/rpc-manual.txt`).
//!
//! WHAT: an app of the UI program (Tales, writing a story with Claude Code) starts a run of an external coding agent. WHY BY HAND: an
//! `ExtRunSpec` holds closures and a run's handle is a pair of channels, neither can cross the connection. So the UI sends the plain parts
//! ([`PlainRunReq`]: no tools, no key), the CORE builds the whole spec ([`ExtAgentFacet::start_plain`]: the agent's key from the person's vault,
//! the audit and usage lines, its own program as the MCP server) and keeps the run as an object of this connection; the UI polls that object for
//! events and answers approvals through it. A run with tools never starts this way (it starts inside the core, like the Chat tile's). The run is
//! stopped when the connection ends or the object is released. No key, no secret and no closure ever crosses.
//! HOW TO REMOVE: delete this file, its `mod` line in lib.rs, its `pub(crate) use` in served_apps.rs and the line in rpc-manual.txt, then run
//! `dist/split/gen_rpc.py` (the trait default comes back).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use iyakki_agent_api::{ExtAgentFacet, ExtRunSpec, PlainRunReq};
use iyakki_shared::agent::{RunEvent, RunHandle, Verdict};
use serde_json::{json, Value};

use crate::served::Served;
use crate::{de, ser, Obj, Registry, RemoteExtAgentFacet};

/// How long a poll waits for news (the line of the connection is shared by every call of the program).
const WAIT: Duration = Duration::from_millis(250);

fn failed(error: String) -> RunHandle {
    let (tx, rx) = channel();
    let (dtx, _drx) = channel();
    let _ = tx.send(RunEvent::Failed { error });
    RunHandle::from_parts(rx, dtx)
}

fn ends(e: &RunEvent) -> bool {
    matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. } | RunEvent::Stopped { .. })
}

/// The program's end: send the plain request, then follow the run object of the core on a thread of its own.
#[allow(non_snake_case)]
pub(crate) fn c_ExtAgentFacet_start(s: &RemoteExtAgentFacet, spec: ExtRunSpec) -> RunHandle {
    let req = match PlainRunReq::from_spec(&spec) {
        Ok(r) => r,
        Err(e) => return failed(e),
    };
    // the key of the spec (if any) is never sent: the core reads the agent's key from its own settings and the person's vault
    drop(spec);
    let run = match s.rpc.call::<u64>("ExtAgentFacet", s.obj, "start", json!([req])) {
        Ok(0) => return failed("the core holds too many objects of this program: close something and try again".into()),
        Ok(id) => id,
        Err(e) => return failed(e),
    };
    let (tx, rx) = channel();
    let (dtx, drx) = channel::<(String, Verdict)>();
    let handle = RunHandle::from_parts(rx, dtx);
    let cancel = handle.cancel_flag();
    let rpc = s.rpc.clone();
    std::thread::spawn(move || {
        let mut cancelled = false;
        loop {
            while let Ok((call, v)) = drx.try_recv() {
                let _ = rpc.call::<bool>("ExtRun", run, "decide", json!([call, v]));
            }
            if cancel.load(Ordering::SeqCst) && !cancelled {
                cancelled = true;
                let _ = rpc.call::<bool>("ExtRun", run, "cancel", json!([]));
            }
            match rpc.call::<Vec<RunEvent>>("ExtRun", run, "poll", json!([])) {
                Ok(events) => {
                    for e in events {
                        let end = ends(&e);
                        if tx.send(e).is_err() {
                            // nobody follows the run any more: stop it
                            let _ = rpc.call::<bool>("ExtRun", run, "cancel", json!([]));
                            rpc.release(run);
                            return;
                        }
                        if end {
                            rpc.release(run);
                            return;
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(RunEvent::Failed { error: e });
                    rpc.release(run);
                    return;
                }
            }
        }
    });
    handle
}

/// The run of the core as an object of the connection.
struct RunObj {
    events: Mutex<Receiver<RunEvent>>,
    decisions: Sender<(String, Verdict)>,
    cancel: Arc<AtomicBool>,
}

impl Drop for RunObj {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

impl Served for RunObj {
    fn iface(&self) -> &'static str {
        "ExtRun"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "poll" => {
                let rx = self.events.lock().unwrap_or_else(PoisonError::into_inner);
                let mut out = Vec::new();
                match rx.recv_timeout(WAIT) {
                    Ok(e) => out.push(e),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => out.push(RunEvent::Failed { error: "the run ended without an answer".into() }),
                }
                while let Ok(e) = rx.try_recv() {
                    out.push(e);
                }
                ser(&out)
            }
            "decide" => {
                let (call, v): (String, Verdict) = de(a)?;
                ser(&self.decisions.send((call, v)).is_ok())
            }
            "cancel" => {
                self.cancel.store(true, Ordering::SeqCst);
                ser(&true)
            }
            other => Err(format!("ExtRun has no call {other}")),
        }
    }
}

/// The core's end: the core builds the spec from the plain request and the run becomes an object of this connection.
#[allow(non_snake_case)]
pub(crate) fn s_ExtAgentFacet_start(t: &Arc<dyn ExtAgentFacet>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (req,): (PlainRunReq,) = de(a)?;
    let h = t.start_plain(req);
    let obj = RunObj { events: Mutex::new(h.events), decisions: h.decisions, cancel: h.cancel };
    ser(&reg.add(Obj::Served(Arc::new(obj))))
}
