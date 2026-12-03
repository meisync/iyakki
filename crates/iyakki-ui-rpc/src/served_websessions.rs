//! The browser sessions of the pixel-stream mode as the program `iyakki-ui` uses them over the core's socket (F-SDK-1421, mode 2 of
//! docs/development/REMOTE-CLIENT-MODES-PLAN.md): the object `WebSessions`, served by the core from its [`Broker`], and [`RemoteWebSessions`], the
//! program's end.
//!
//! The socket is the program's to call, so "the core calls `session.open`" is a mailbox: the core queues the open command with a core-minted token
//! and the program takes it with `poll` (a short call, every 25 to 250 ms), then asks the core to `redeem` the token before it draws anything.
//! What crosses:
//! * `poll() -> [Cmd]`: the commands of every session, oldest first (input, size, close, display-list requests). Every call is also "the program
//!   is here": the core refuses new sessions while it is not.
//! * `redeem(session, account, token)`: the single-use check that the core really signed that account in for that session.
//! * `report(session, account, Report)`: the picture is ready, the pointer, a copy, speech, an answer. Held to the account the session belongs to.
//! * `frame_dir()`: the folder of the per-session picture files (the core's, never one the program names).
//!
//! The picture itself is a file (`iyakki_websession::frame`), not a call. Nothing here makes up a success: a report for a session that was not
//! redeemed, or that is another account's, is refused with the reason.

use std::sync::Arc;

use iyakki_websession::{Broker, Cmd, Report};
use serde_json::{json, Value};

use crate::served::Served;
use crate::{de, ser, Obj, Registry, Rpc};

const IFACE: &str = "WebSessions";

/// The core's end: the broker as the root object `WebSessions`.
pub fn serve_web_sessions(broker: Arc<Broker>) -> Obj {
    Obj::Served(Arc::new(WebSessionsObj { broker }))
}

struct WebSessionsObj {
    broker: Arc<Broker>,
}

impl Served for WebSessionsObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "poll" => ser(&self.broker.poll()),
            "redeem" => de::<(String, String, String)>(a).and_then(|(session, who, token)| self.broker.redeem(&session, &who, &token).and_then(|()| ser(&true))),
            "report" => de::<(String, String, Report)>(a).and_then(|(session, who, report)| self.broker.report(&session, &who, report).and_then(|()| ser(&true))),
            "frame_dir" => ser(&self.broker.frame_dir().display().to_string()),
            other => Err(format!("WebSessions has no call {other}")),
        }
    }
}

/// The program's end of the object `WebSessions`.
#[derive(Clone)]
pub struct RemoteWebSessions {
    rpc: Rpc,
}

impl RemoteWebSessions {
    /// Ask the core for its browser-session object; `None` when this core does not serve one (an older core, or one built without the browser front end).
    pub fn connect(rpc: &Rpc) -> Option<RemoteWebSessions> {
        let me = RemoteWebSessions { rpc: rpc.clone() };
        me.frame_dir().ok()?;
        Some(me)
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, 0, method, args)
    }

    /// What the core queued for the program's sessions.
    pub fn poll(&self) -> Result<Vec<Cmd>, String> {
        self.ask("poll", json!([]))
    }

    /// The core's answer to "is this token the one you minted for this session and account": `Ok` once, `Err(reason)` otherwise.
    pub fn redeem(&self, session: &str, account: &str, token: &str) -> Result<(), String> {
        self.ask::<bool>("redeem", json!([session, account, token])).map(|_| ())
    }

    pub fn report(&self, session: &str, account: &str, r: &Report) -> Result<(), String> {
        self.ask::<bool>("report", json!([session, account, r])).map(|_| ())
    }

    /// The folder the core keeps the picture files in.
    pub fn frame_dir(&self) -> Result<std::path::PathBuf, String> {
        self.ask::<String>("frame_dir", json!([])).map(std::path::PathBuf::from)
    }
}
