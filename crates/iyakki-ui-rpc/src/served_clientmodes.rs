//! The remote client mode picker as the program `iyakki-ui` uses it over the core's socket (F-SDK-1424, docs/development/REMOTE-CLIENT-MODES-PLAN.md
//! section 7): the root object `ClientModes`, served by the core from its [`ModeBook`], and [`RemoteClientModes`], the program's end.
//!
//! Every call names the account it is for (the first argument) and the core holds it to the account it bound to the connection (a password the core
//! checked): a program that names another account is refused with the reason, and a connection nobody signed in on is refused, so a program cannot
//! read or change the choice of another account however it forges its arguments. The machine default is for administrators: the core reads the
//! account's role itself (the book's `ModeEnv`), never the program's word. Every change is audited by the book (`remote.mode.set` with old and new).
//!
//! * `status(user) -> ModeStatus`: the picker's view for that person.
//! * `set_default(user, mode)`: an administrator's machine default.
//! * `set_person(user, mode)`: the person's own choice (`"default"` goes back to the machine default).

use std::sync::Arc;

use iyakki_shared::remotemodes::{Mode, ModeBook, ModeStatus};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::served_login::bound;
use crate::{de, ser, Obj, Registry, Rpc};

const IFACE: &str = "ClientModes";

/// The core's end: the book as the root object `ClientModes`.
pub fn serve_client_modes(book: Arc<ModeBook>) -> Obj {
    Obj::Served(Arc::new(ClientModesObj { book }))
}

struct ClientModesObj {
    book: Arc<ModeBook>,
}

fn mode_of(word: &str) -> Result<Mode, String> {
    Mode::parse(word).ok_or_else(|| format!("{word} is not a remote client mode (frame, pixel or browser)"))
}

impl Served for ClientModesObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = bound(reg)?.ok_or_else(|| format!("{NOT_SERVED}: the call names no acting person"))?;
        // the account the call is about is the first argument, and it must be the one signed in on this connection
        let named = |a: &Value| -> Result<String, String> {
            let n = a.get(0).and_then(Value::as_str).ok_or_else(|| format!("{NOT_SERVED}: the call names no account"))?;
            if n != me {
                return Err(format!("{NOT_SERVED}: {me} is signed in on this connection and may not act as {n}"));
            }
            Ok(me.clone())
        };
        let who = named(&a)?;
        match method {
            "status" => ser(&self.book.status(&who)),
            "set_default" => de::<(String, String)>(a).and_then(|(_, m)| self.book.set_default(&who, mode_of(&m)?).map_err(|e| e.to_string()).and_then(|s| ser(&s))),
            "set_person" => de::<(String, String)>(a).and_then(|(_, m)| {
                let mode = if m == "default" { None } else { Some(mode_of(&m)?) };
                self.book.set_person(&who, mode).map_err(|e| e.to_string()).and_then(|s| ser(&s))
            }),
            other => Err(format!("ClientModes has no call {other}")),
        }
    }
}

/// The program's end of the object `ClientModes`.
#[derive(Clone)]
pub struct RemoteClientModes {
    rpc: Rpc,
}

impl RemoteClientModes {
    pub fn new(rpc: &Rpc) -> RemoteClientModes {
        RemoteClientModes { rpc: rpc.clone() }
    }

    /// The picker's view for `user`; an `Err` says why not (an older core that serves no picker, nobody or another account signed in).
    pub fn status(&self, user: &str) -> Result<ModeStatus, String> {
        self.rpc.call::<ModeStatus>(IFACE, 0, "status", json!([user]))
    }

    pub fn set_default(&self, user: &str, mode: Mode) -> Result<ModeStatus, String> {
        self.rpc.call::<ModeStatus>(IFACE, 0, "set_default", json!([user, mode.name()]))
    }

    /// `None`: back to the machine default.
    pub fn set_person(&self, user: &str, mode: Option<Mode>) -> Result<ModeStatus, String> {
        self.rpc.call::<ModeStatus>(IFACE, 0, "set_person", json!([user, mode.map_or("default", Mode::name)]))
    }
}

impl iyakki_shared::remotemodes::ModesClient for RemoteClientModes {
    fn status(&self, user: &str) -> Result<ModeStatus, String> {
        RemoteClientModes::status(self, user)
    }
    fn set_default(&self, user: &str, mode: Mode) -> Result<ModeStatus, String> {
        RemoteClientModes::set_default(self, user, mode)
    }
    fn set_person(&self, user: &str, mode: Option<Mode>) -> Result<ModeStatus, String> {
        RemoteClientModes::set_person(self, user, mode)
    }
}
