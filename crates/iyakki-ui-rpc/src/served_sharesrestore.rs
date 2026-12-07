//! The shares marked "keep running" start again at sign-in, for the UI program (F-SDK-7493). The shell calls
//! `services.b0().shares_restore(admin, policy, user, audit)` at every sign-in; the program's proxy used to leave the call at the trait default (nothing
//! happens), so a share kept running did not start again after the program restarted.
//!
//! What: a policy and a closure cannot cross the socket, so the proxy sends NO argument. The core takes the account, the right (administrator or not), the
//! policy and the audit sink from the connection itself and runs the real `shares_restore` for THAT account only.
//! Who: the account signed in on the connection; nobody signed in is refused in words. The shell's own `user` word is dropped on purpose (stricter than
//! believing it): a connection can never restore another account's shares.
//! Audit: one line `shares.restore` with the account and "done" (the manager writes its own lines for each share it starts); never a folder or a password.
//! How to remove: delete this file, its `pub(crate) use` in `served_apps.rs`, the `mod` line in `lib.rs`, the entry in `dist/split/rpc-manual.txt` and rerun
//! `dist/split/gen_rpc.py`; the call is then the trait default again.

// the names `s_<Trait>_<fn>` and `c_<Trait>_<fn>` are the generator's (dist/split/gen_rpc.py), not Rust's snake case
#![allow(non_snake_case)]

use std::sync::Arc;

use iyakki_agent_api::B0Services;
use iyakki_sec::policy::{Policy, Role};
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{ser, Registry, RemoteB0Services};

const IFACE: &str = "B0Services";

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// Restore the connection's own account's shares: the right and the policy are read from the core's accounts, the audit sink is the core's.
pub(crate) fn s_B0Services_shares_restore(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))?;
    let admin = reg.role_of(&me)? == Role::Admin;
    let policy = reg.policy_of(&me)?;
    let sink = reg.side().audit;
    let who = me.clone();
    let line = sink.clone();
    let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |event, detail| {
        if let Some(f) = &sink {
            f(event, &format!("{who} {detail}"));
        }
    });
    t.shares_restore(admin, policy, &me, audit);
    if let Some(f) = line {
        f("shares.restore", &format!("{me} via the UI program: done"));
    }
    ser(&true)
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The proxy: ask the core to restore; the shell's arguments are dropped. A failure is written to the program's log in words (the call has no answer).
pub(crate) fn c_B0Services_shares_restore(s: &RemoteB0Services, _admin: bool, _policy: Policy, _user: &str, _audit: Arc<dyn Fn(&str, &str) + Send + Sync>) {
    if let Err(e) = s.rpc.call::<Value>(IFACE, s.obj, "shares_restore", json!([])) {
        eprintln!("iyakki-ui: shares restore: the core did not do it: {e}");
    }
}
