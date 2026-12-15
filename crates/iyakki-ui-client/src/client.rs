//! The client end: [`Connection`] sends one request at a time over a stream and reads the answer; [`RemoteSettings`] is the `Settings`
//! trait of the contract over it, so a screen written against the trait does not know whether the machine is in the same process.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};

use crate::*;

fn transport_error(why: &str) -> CallError {
    CallError::new(ErrorCode::Offline, "client.transport", &format!("The machine did not answer: {why}.")).hint("Check that the machine is on and the address is right, then try again.")
}

/// A late answer of an earlier call, dropped: logged so a slow machine can be found (the screen program's log is the person's to read).
fn note_stray(was: u64, now: u64) {
    eprintln!("iyakki-ui-client: dropped the late answer of request {was} (waiting for {now}): the machine took longer than this client waited");
}

fn not_asked(id: u64) -> CallError {
    CallError::new(ErrorCode::Internal, "client.out_of_step", &format!("The machine answered a different request (number {id}, which was never asked)."))
}

pub struct Connection {
    out: Box<dyn Write + Send>,
    input: BufReader<Box<dyn Read + Send>>,
    next: u64,
    /// Lines the machine pushed between answers (`{"push":..}`), kept for the facet that subscribed (see `facets`).
    pushed: std::collections::VecDeque<Value>,
    /// The unix socket itself, when there is one: a block comes over it as a descriptor, which a buffered reader would drop.
    #[cfg(unix)]
    raw: Option<std::os::unix::net::UnixStream>,
    /// How to make the connection again when the machine closed it (KI-9469): set for a unix socket made by `unix`.
    redial: Option<Box<dyn Fn() -> CallResult<Connection> + Send>>,
}

impl Connection {
    /// Over any pair of streams (a test passes in-memory ones).
    pub fn new(input: Box<dyn Read + Send>, out: Box<dyn Write + Send>) -> Connection {
        Connection { out, input: BufReader::new(input), next: 1, pushed: Default::default(), #[cfg(unix)] raw: None, redial: None }
    }

    /// Over TCP; every read and write gives up after `timeout`.
    pub fn tcp(addr: impl ToSocketAddrs, timeout: Duration) -> CallResult<Connection> {
        let a = addr.to_socket_addrs().map_err(|e| transport_error(&e.to_string()))?.next().ok_or_else(|| transport_error("no address"))?;
        let s = TcpStream::connect_timeout(&a, timeout).map_err(|e| transport_error(&e.to_string()))?;
        s.set_read_timeout(Some(timeout)).and_then(|_| s.set_write_timeout(Some(timeout))).map_err(|e| transport_error(&e.to_string()))?;
        let r = s.try_clone().map_err(|e| transport_error(&e.to_string()))?;
        Ok(Connection::new(Box::new(r), Box::new(s)))
    }

    /// Over a unix socket the machine listens on; every read and write gives up after `timeout`.
    #[cfg(unix)]
    pub fn unix(path: impl AsRef<std::path::Path>, timeout: Duration) -> CallResult<Connection> {
        let s = std::os::unix::net::UnixStream::connect(path.as_ref()).map_err(|e| transport_error(&e.to_string()))?;
        s.set_read_timeout(Some(timeout)).and_then(|_| s.set_write_timeout(Some(timeout))).map_err(|e| transport_error(&e.to_string()))?;
        let r = s.try_clone().map_err(|e| transport_error(&e.to_string()))?;
        let raw = s.try_clone().map_err(|e| transport_error(&e.to_string()))?;
        let mut c = Connection::new(Box::new(r), Box::new(s));
        c.raw = Some(raw);
        let (path, again) = (path.as_ref().to_path_buf(), timeout);
        c.redial = Some(Box::new(move || {
            let mut n = Connection::unix(&path, again)?;
            n.redial = None;
            Ok(n)
        }));
        Ok(c)
    }

    /// Make the stream again (a closed one: the core drops a connection it no longer wants). One try; the request counter and pushed lines stay.
    fn reconnect(&mut self) -> bool {
        let Some(redial) = self.redial.take() else { return false };
        let ok = match redial() {
            Ok(n) => {
                self.out = n.out;
                self.input = n.input;
                #[cfg(unix)]
                {
                    self.raw = n.raw;
                }
                true
            }
            Err(_) => false,
        };
        self.redial = Some(redial);
        ok
    }

    /// End the connection now: the streams are dropped (the socket is closed for the core), and every later call fails as "the machine did not answer".
    /// A handle that is kept for the rest of the program (a browser tab's, F-SDK-1443) closes its connection with this when the tab ends.
    pub fn close(&mut self) {
        let _ = self.out.flush();
        self.out = Box::new(std::io::sink());
        self.input = BufReader::new(Box::new(std::io::empty()));
        #[cfg(unix)]
        {
            self.raw = None;
        }
    }

    /// Ask for a bulk block by name (`bulk.get`): the machine hands it over as a sealed memory file beside the answer line (unix socket only).
    #[cfg(unix)]
    pub fn bulk_get(&mut self, name: &str) -> CallResult<Vec<u8>> {
        let Some(raw) = self.raw.as_ref() else {
            return Err(CallError::new(ErrorCode::Unsupported, "client.no_bulk", "Only a unix socket connection can receive a block."));
        };
        let id = self.next;
        self.next += 1;
        let mut line = serde_json::to_string(&Request { id, call: "bulk.get".into(), args: json!({ "name": name }) }).map_err(|e| CallError::new(ErrorCode::Internal, "client.encode", &e.to_string()))?;
        line.push('\n');
        self.out.write_all(line.as_bytes()).and_then(|_| self.out.flush()).map_err(|e| transport_error(&e.to_string()))?;
        // an error answer is an ordinary line (no descriptor): the same receive reads both
        let (answer, fd) = crate::ipc::recv_with_fd(raw, MAX_LINE).map_err(|e| transport_error(&e.to_string()))?;
        let mut answer = answer;
        let mut fd = fd;
        let r = loop {
            let r: Response = serde_json::from_str(answer.trim_end()).map_err(|e| CallError::new(ErrorCode::Internal, "client.bad_answer", &format!("The machine sent something that is not an answer: {e}.")))?;
            if r.id < id {
                // the late answer of a call this client gave up on: dropped (with its block, if it came with one), the wait goes on
                note_stray(r.id, id);
                drop(fd.take());
                let (a, f) = crate::ipc::recv_with_fd(raw, MAX_LINE).map_err(|e| transport_error(&e.to_string()))?;
                answer = a;
                fd = f;
                continue;
            }
            if r.id > id {
                return Err(not_asked(r.id));
            }
            break r;
        };
        if let Some(e) = r.err {
            return Err(e);
        }
        let fd = fd.ok_or_else(|| CallError::new(ErrorCode::Internal, "client.no_block", "The machine said a block was coming but sent none."))?;
        crate::ipc::read_bulk(fd).map_err(|e| CallError::new(ErrorCode::Internal, "client.bad_block", &e.to_string()))
    }

    /// Read lines until the answer of request `id`. A pushed line is kept. The answer of an EARLIER request is the late answer of a call this client
    /// gave up on (a read timeout while the machine was busy): it is dropped and logged, never taken for this call's answer, and the wait goes on.
    /// An answer of a request that was never sent is an error in words; the connection stays usable.
    fn read_answer(&mut self, id: u64) -> CallResult<Response> {
        loop {
            let answer = self.read_line()?;
            let v = serde_json::from_str::<Value>(answer.trim_end());
            if let Ok(v) = &v {
                if v.get("push").is_some() {
                    self.keep_push(v.clone());
                    continue;
                }
            }
            let r: Response = serde_json::from_str(answer.trim_end()).map_err(|e| CallError::new(ErrorCode::Internal, "client.bad_answer", &format!("The machine sent something that is not an answer: {e}.")))?;
            if r.id < id {
                note_stray(r.id, id);
                continue;
            }
            if r.id > id {
                return Err(not_asked(r.id));
            }
            return Ok(r);
        }
    }

    /// One call: the typed answer of the machine, or its `CallError` as it came.
    pub fn call(&mut self, call: &str, args: Value) -> CallResult<Value> {
        let id = self.next;
        self.next += 1;
        let mut line = serde_json::to_string(&Request { id, call: call.into(), args }).map_err(|e| CallError::new(ErrorCode::Internal, "client.encode", &e.to_string()))?;
        if line.len() >= MAX_LINE {
            return Err(CallError::new(ErrorCode::InvalidInput, "client.too_big", "That request is too big to send."));
        }
        line.push('\n');
        let sent = self.out.write_all(line.as_bytes()).and_then(|_| self.out.flush());
        if let Err(e) = sent {
            // nothing reached the machine: make the connection again once and send the same line (KI-9469: a closed second connection was never made again)
            if !self.reconnect() {
                return Err(transport_error(&e.to_string()));
            }
            self.out.write_all(line.as_bytes()).and_then(|_| self.out.flush()).map_err(|e| transport_error(&e.to_string()))?;
        }
        let r = match self.read_answer(id) {
            Ok(r) => r,
            Err(e) => {
                // the machine closed the connection before it answered: the call may have been done, so it is not sent again; the next call has a live connection
                if e.message.contains("the connection was closed") {
                    self.reconnect();
                }
                return Err(e);
            }
        };
        match (r.ok, r.err) {
            (Some(v), None) => Ok(v),
            (None, Some(e)) => Err(e),
            _ => Err(CallError::new(ErrorCode::Internal, "client.bad_answer", "The answer has neither a result nor an error, or both.")),
        }
    }

    fn read_line(&mut self) -> CallResult<String> {
        let mut answer = String::new();
        let n = (&mut self.input).take(MAX_LINE as u64 + 1).read_line(&mut answer).map_err(|e| transport_error(&e.to_string()))?;
        if n == 0 {
            return Err(transport_error("the connection was closed"));
        }
        if answer.len() > MAX_LINE {
            return Err(CallError::new(ErrorCode::Internal, "client.too_big_answer", "The machine sent an answer that is too big."));
        }
        Ok(answer)
    }

    fn keep_push(&mut self, v: Value) {
        // a machine that pushes without end cannot make the client grow without end: the oldest line goes
        if self.pushed.len() >= 1024 {
            self.pushed.pop_front();
        }
        self.pushed.push_back(v);
    }

    /// The lines the machine pushed that have arrived so far.
    pub fn take_pushed(&mut self) -> Vec<Value> {
        self.pushed.drain(..).collect()
    }

    /// Wait for the next pushed line (until the stream's read timeout); a line that is an answer to nothing is an error.
    pub fn read_push(&mut self) -> CallResult<()> {
        let line = self.read_line()?;
        match serde_json::from_str::<Value>(line.trim_end()) {
            Ok(v) if v.get("push").is_some() => {
                self.keep_push(v);
                Ok(())
            }
            _ => Err(CallError::new(ErrorCode::Internal, "client.out_of_step", "The machine sent an answer when none was asked for.")),
        }
    }

    pub fn hello(&mut self) -> CallResult<Hello> {
        let v = self.call("hello", Value::Null)?;
        serde_json::from_value(v).map_err(|e| CallError::new(ErrorCode::Internal, "client.bad_hello", &e.to_string()))
    }

    /// Say what this UI would like to use and learn what it may: the screens whose domain is `missing` are hidden, not failed.
    pub fn negotiate(&mut self, wants: &[&str]) -> CallResult<(Hello, Negotiated)> {
        let hello = self.hello()?;
        let mine = ClientHello { contract: CONTRACT_VERSION, wants: wants.iter().map(|s| s.to_string()).collect() };
        let n = negotiate(&hello, &mine);
        if n.version.is_none() {
            let why = n.say(&hello, &mine).unwrap_or_else(|| "no common contract version".into());
            return Err(CallError::new(ErrorCode::VersionMismatch, "client.version", &why));
        }
        Ok((hello, n))
    }
}

/// `Settings` over a [`Connection`]. The `CallContext` argument is ignored on purpose: who the caller is, is decided by the machine's end of
/// the transport (its scopes, its transport kind), never by what a client says.
pub struct RemoteSettings {
    conn: Mutex<Connection>,
}

impl RemoteSettings {
    pub fn new(conn: Connection) -> RemoteSettings {
        RemoteSettings { conn: Mutex::new(conn) }
    }

    fn call<T: serde::de::DeserializeOwned>(&self, call: &str, args: Value) -> CallResult<T> {
        let v = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner).call(call, args)?;
        serde_json::from_value(v).map_err(|e| CallError::new(ErrorCode::Internal, "client.bad_answer", &format!("The answer to {call} has the wrong shape: {e}.")))
    }
}

impl Settings for RemoteSettings {
    fn schema(&self, _: &CallContext) -> CallResult<Vec<SettingSpec>> {
        self.call("settings.schema", Value::Null)
    }
    fn get(&self, _: &CallContext, key: &str) -> CallResult<SettingValue> {
        self.call("settings.get", json!({"key": key}))
    }
    fn set(&self, _: &CallContext, key: &str, value: SettingValue, idem: Option<&IdempotencyKey>) -> CallResult<SettingChange> {
        self.call("settings.set", json!({"key": key, "value": value, "idempotency_key": idem.map(IdempotencyKey::as_str)}))
    }
    fn watch(&self, _: &CallContext, key: Option<&str>, resume: Resume, limit: usize) -> CallResult<EventBatch<SettingEvent>> {
        self.call("settings.watch", json!({"key": key, "resume": resume, "limit": limit}))
    }
}

/// `Vault` over a [`Connection`]. There is no `unlock` here: it needs the machine's own seat, which no transport carries.
pub struct RemoteVault {
    conn: std::sync::Arc<Mutex<Connection>>,
}

/// `Flows` over a [`Connection`].
pub struct RemoteFlows {
    conn: std::sync::Arc<Mutex<Connection>>,
}

/// One connection shared by the domains of a UI (each call still goes one at a time).
pub struct Remote {
    conn: std::sync::Arc<Mutex<Connection>>,
}

impl Remote {
    /// The shared connection, for the facets that carry their own state (the assistant's pushed events).
    pub fn connection(&self) -> std::sync::Arc<Mutex<Connection>> {
        self.conn.clone()
    }
}

fn typed<T: serde::de::DeserializeOwned>(conn: &Mutex<Connection>, call: &str, args: Value) -> CallResult<T> {
    let v = conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner).call(call, args)?;
    serde_json::from_value(v).map_err(|e| CallError::new(ErrorCode::Internal, "client.bad_answer", &format!("The answer to {call} has the wrong shape: {e}.")))
}

impl Remote {
    pub fn new(conn: Connection) -> Remote {
        Remote { conn: std::sync::Arc::new(Mutex::new(conn)) }
    }
    pub fn vault(&self) -> RemoteVault {
        RemoteVault { conn: self.conn.clone() }
    }
    pub fn flows(&self) -> RemoteFlows {
        RemoteFlows { conn: self.conn.clone() }
    }
    pub fn appevents(&self) -> RemoteAppEvents {
        RemoteAppEvents { conn: self.conn.clone() }
    }
    pub fn settings(&self) -> RemoteSharedSettings {
        RemoteSharedSettings { conn: self.conn.clone() }
    }
}

/// `appevents.*` over the shared connection of a [`Remote`] (F-SDK-202): the machine's app events as a client device hears them.
pub struct RemoteAppEvents {
    conn: std::sync::Arc<Mutex<Connection>>,
}

impl RemoteAppEvents {
    pub fn register(&self, event: &str, filter: &str) -> CallResult<()> {
        typed::<Value>(&self.conn, "appevents.register", json!({"event": event, "filter": filter})).map(|_| ())
    }
    /// Events after `resume` (continue with the batch's `next`).
    pub fn events(&self, resume: Resume, limit: usize) -> CallResult<EventBatch<AppEventBody>> {
        typed(&self.conn, "appevents.events", json!({"resume": resume, "limit": limit}))
    }
}

/// `Settings` over the shared connection of a [`Remote`].
pub struct RemoteSharedSettings {
    conn: std::sync::Arc<Mutex<Connection>>,
}

impl Settings for RemoteSharedSettings {
    fn schema(&self, _: &CallContext) -> CallResult<Vec<SettingSpec>> {
        typed(&self.conn, "settings.schema", Value::Null)
    }
    fn get(&self, _: &CallContext, key: &str) -> CallResult<SettingValue> {
        typed(&self.conn, "settings.get", json!({"key": key}))
    }
    fn set(&self, _: &CallContext, key: &str, value: SettingValue, idem: Option<&IdempotencyKey>) -> CallResult<SettingChange> {
        typed(&self.conn, "settings.set", json!({"key": key, "value": value, "idempotency_key": idem.map(IdempotencyKey::as_str)}))
    }
    fn watch(&self, _: &CallContext, key: Option<&str>, resume: Resume, limit: usize) -> CallResult<EventBatch<SettingEvent>> {
        typed(&self.conn, "settings.watch", json!({"key": key, "resume": resume, "limit": limit}))
    }
}

impl RemoteVault {
    pub fn status(&self) -> CallResult<VaultStatus> {
        typed(&self.conn, "vault.status", Value::Null)
    }
    pub fn lock(&self) -> CallResult<VaultStatus> {
        typed(&self.conn, "vault.lock", Value::Null)
    }
    pub fn use_secret(&self, action: &str, idem: Option<&IdempotencyKey>) -> CallResult<ActionOutcome> {
        typed(&self.conn, "vault.use", json!({"action": action, "idempotency_key": idem.map(IdempotencyKey::as_str)}))
    }
}

impl RemoteFlows {
    pub fn list(&self) -> CallResult<Vec<FlowInfo>> {
        typed(&self.conn, "flows.list", Value::Null)
    }
    pub fn start(&self, flow: &str, idem: &IdempotencyKey) -> CallResult<RunId> {
        typed(&self.conn, "flows.start", json!({"flow": flow, "idempotency_key": idem.as_str()}))
    }
    pub fn stop(&self, run: &RunId) -> CallResult<RunStatus> {
        typed(&self.conn, "flows.stop", json!({"run": run}))
    }
    pub fn status(&self, run: &RunId) -> CallResult<RunStatus> {
        typed(&self.conn, "flows.status", json!({"run": run}))
    }
    pub fn events(&self, run: Option<&RunId>, resume: Resume, limit: usize) -> CallResult<EventBatch<FlowEvent>> {
        typed(&self.conn, "flows.events", json!({"run": run, "resume": resume, "limit": limit}))
    }
    pub fn approve(&self, run: &RunId, approval_id: &str, allow: bool) -> CallResult<RunStatus> {
        typed(&self.conn, "flows.approve", json!({"run": run, "approval_id": approval_id, "allow": allow}))
    }
}
