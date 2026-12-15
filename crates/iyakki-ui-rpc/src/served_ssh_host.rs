//! The CLI tile's Connections tab over the UI socket (Connect, Log in, Make key). `SshHost::run`, `interactive` and `generate_key` took an I/O object
//! of the program (a sink, a pseudo-terminal link, a closure that stores the private key), so the proxy kept the trait's default and every press
//! answered `unavailable: this core does not serve this call`. Here the core stays the authority and the program holds no object of the core's:
//!
//! * `run` (Connect) is a JOB of the core: the core runs the SSH client with its own stored host keys and the vault key, in its own working
//!   folder (the program's folder is never used); every output chunk comes back as a piece of the job and the answer is the client's own;
//! * `interactive` (Log in) hands the program a remote link: the core keeps the pseudo-terminal (`SshHost::login`), the program sends keys and reads bytes;
//! * `generate_key` (Make key) is made in the core, which keeps the private half in the person's vault (`generate_key_in_vault`): the program's
//!   store closure is never called and the private key never crosses; only the public line comes back.
//!
//! No password is typed on a command line and none crosses here: the client runs with `BatchMode`, so a connection uses a vault key.

#![allow(non_snake_case)] // the generator names the hand-written entry points c_<Trait>_<method> and s_<Trait>_<method>
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

use iyakki_agent_api::SshHost;
use iyakki_shared::exec::Sink;
use iyakki_vt::{Link, LinkState};
use serde_json::{json, Value};

use crate::served::Served;
use crate::served_jobs::{finish_job, start_job};
use crate::{de, ser, Obj, Registry, RemoteSshHost, Rpc};

/// The most bytes one read of a login hands over.
const READ_MAX: usize = 32 * 1024;

// ---------------------------------------------------------------------------------------------------------------- the program's end

pub(crate) fn c_SshHost_run(s: &RemoteSshHost, args: &[String], _cwd: &Path, seconds: u64, sink: Option<Sink>) -> Result<String, String> {
    let id = s.rpc.call::<u64>("SshHost", s.obj, "run", json!([args, seconds]));
    finish_job::<Result<String, String>>(&s.rpc, id, &mut |piece| {
        if let Some(k) = &sink {
            k(piece);
        }
    })
}

pub(crate) fn c_SshHost_generate_key(s: &RemoteSshHost, name: &str, comment: &str, _store: &dyn Fn(&str, &str) -> Result<(), String>) -> Result<String, String> {
    s.rpc.call::<Result<String, String>>("SshHost", s.obj, "generate_key_in_vault", json!([name, comment]))?
}

pub(crate) fn c_SshHost_interactive(s: &RemoteSshHost, args: &[String], _cwd: &Path, cols: usize, rows: usize) -> Result<(Box<dyn Link>, Box<dyn std::any::Any + Send>), String> {
    let id = s.rpc.call::<Result<u64, String>>("SshHost", s.obj, "interactive", json!([args, cols, rows]))??;
    Ok((Box::new(RemoteLogin { rpc: s.rpc.clone(), id, closed: false }), Box::new(())))
}

/// The pseudo-terminal of the core as a link of the program.
struct RemoteLogin {
    rpc: Rpc,
    id: u64,
    closed: bool,
}

impl Link for RemoteLogin {
    fn read(&mut self, out: &mut Vec<u8>) -> LinkState {
        if self.closed {
            return LinkState::Closed;
        }
        match self.rpc.call::<(Vec<u8>, bool)>("SshLogin", self.id, "read", json!([])) {
            Ok((bytes, closed)) => {
                out.extend_from_slice(&bytes);
                if closed {
                    self.closed = true;
                    return LinkState::Closed;
                }
                LinkState::Open
            }
            Err(_) => {
                self.closed = true;
                LinkState::Closed
            }
        }
    }
    fn write(&mut self, bytes: &[u8]) {
        let _ = self.rpc.call::<bool>("SshLogin", self.id, "write", json!([bytes]));
    }
    fn resize(&mut self, cols: u16, rows: u16) {
        let _ = self.rpc.call::<bool>("SshLogin", self.id, "resize", json!([cols, rows]));
    }
    fn exit_code(&mut self) -> Option<i32> {
        self.rpc.call::<Option<i32>>("SshLogin", self.id, "exit_code", json!([])).ok().flatten()
    }
    fn close(&mut self) {
        let _ = self.rpc.call::<bool>("SshLogin", self.id, "close", json!([]));
        self.closed = true;
    }
}

impl Drop for RemoteLogin {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.rpc.call::<bool>("SshLogin", self.id, "close", json!([]));
        }
        self.rpc.release(self.id);
    }
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

pub(crate) fn s_SshHost_run(t: &Arc<dyn SshHost>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (args, seconds): (Vec<String>, u64) = de(a)?;
    let t = t.clone();
    start_job(reg, move |say| {
        // the client may write from a thread of its own: the pieces travel through a channel to the thread of the job
        let (tx, rx) = mpsc::channel::<String>();
        let tx = Mutex::new(tx);
        let sink: Sink = Arc::new(move |piece: &str| {
            let _ = tx.lock().unwrap_or_else(PoisonError::into_inner).send(piece.to_string());
        });
        let runner = std::thread::spawn(move || t.run(&args, &std::env::temp_dir(), seconds, Some(sink)));
        while let Ok(piece) = rx.recv() {
            say(&piece);
        }
        let r = runner.join().unwrap_or_else(|_| Err("the SSH client stopped unexpectedly".into()));
        serde_json::to_value(r).unwrap_or(Value::Null)
    })
}

pub(crate) fn s_SshHost_generate_key(t: &Arc<dyn SshHost>, _reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (name, comment): (String, String) = de(a)?;
    ser(&t.generate_key_in_vault(&name, &comment))
}

pub(crate) fn s_SshHost_interactive(t: &Arc<dyn SshHost>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (args, cols, rows): (Vec<String>, usize, usize) = de(a)?;
    match t.login(&args, &std::env::temp_dir(), cols, rows) {
        Ok((link, keep)) => ser(&Ok::<u64, String>(reg.add(Obj::Served(Arc::new(LoginObj { st: Mutex::new((link, keep)) }))))),
        Err(e) => ser(&Err::<u64, String>(e)),
    }
}

/// One login of the core: the pseudo-terminal and what must stay alive while it runs.
struct LoginObj {
    st: Mutex<(Box<dyn Link + Send>, Box<dyn std::any::Any + Send>)>,
}

impl Served for LoginObj {
    fn iface(&self) -> &'static str {
        "SshLogin"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let mut g = self.st.lock().unwrap_or_else(PoisonError::into_inner);
        let link = &mut g.0;
        match method {
            "read" => {
                let mut out = Vec::new();
                let state = link.read(&mut out);
                out.truncate(READ_MAX);
                ser(&(out, state == LinkState::Closed))
            }
            "write" => {
                let (bytes,): (Vec<u8>,) = de(a)?;
                link.write(&bytes);
                ser(&true)
            }
            "resize" => {
                let (cols, rows): (u16, u16) = de(a)?;
                link.resize(cols, rows);
                ser(&true)
            }
            "exit_code" => ser(&link.exit_code()),
            "close" => {
                link.close();
                ser(&true)
            }
            other => Err(format!("SshLogin has no call {other}")),
        }
    }
}
