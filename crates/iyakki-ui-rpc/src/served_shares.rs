//! The Shared folders page over the UI socket (F-SPLIT-10, D-SPLIT-10-SHARES): `SharedFolderMgr` (make, change, start, stop, delete, new link, the list) as the
//! object `CoreShares`. Before this Save of a share answered "this core does not serve this call" (KI-1089).
//!
//! The rules, kept in this one file:
//! * Who: every call names the person as argument 0, held by `served_auth::RULES` to the account signed in on the connection (and checked again here). The
//!   manager is built in the core for THAT account, from the account's own role and policy (`served_auth`'s reading, never the program's claim), and the
//!   manager itself decides which folders the person may share (the same `allow` and `scope` as on the core's own page). Nobody else's shares are reachable.
//! * What: the folder of a share is what the person typed; the manager refuses a folder the account may not share. `create_package_drop` takes a path the
//!   program would choose and is not served (it stays a call of the core: see [`CORE_ONLY`]).
//! * Audit: every change, done or refused, is one audit line of the core (`shares.ui.<call>`: who, the share's id or name, done or the reason). A password
//!   and a folder path are never in it. The manager writes its own lines as before.
//! * A password crosses once, inside the draft of `create` or `update`, on the local socket; nothing ever sends it back (a list holds no password).

use std::sync::{Arc, Mutex, PoisonError};

use iyakki_agent_api::SharedFolderMgr;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::sharedfolder::{Draft, ShareCfg, ShareInfo};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreShares";

/// What the core makes a person's manager from: the person, whether the account is an administrator, the account's own policy and a place for the manager's
/// audit lines; and the machine's addresses on the local network (for the links).
#[derive(Clone)]
pub struct SharesOf {
    pub manager: Arc<dyn Fn(&str, bool, &Policy, Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn SharedFolderMgr> + Send + Sync>,
    pub lan: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
}

/// Every call of `SharedFolderMgr` that is served, and the ones that are not with the reason (the golden guard compares both with the trait).
#[cfg(test)]
pub(crate) const SERVED: &[&str] = &["create", "update", "delete", "start", "stop", "new_token", "tick", "list", "get"];
#[cfg(test)]
pub(crate) const CORE_ONLY: &[(&str, &str)] = &[("create_package_drop", "it takes a folder the program would choose, and only the add-on installer asks for it; it stays a call of the core")];

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's shared-folder managers as the object `CoreShares`.
pub fn serve_core_shares(of: SharesOf) -> Obj {
    Obj::Served(Arc::new(SharesObj { of }))
}

pub(crate) fn serve_shares_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_shares" => crate::served::ServedParts::need(&root.parts.shares, "shared folders").and_then(|of| ser(&reg.add(serve_core_shares(of)))),
        _ => return None,
    })
}

struct SharesObj {
    of: SharesOf,
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, what: &str, outcome: &Result<(), String>) {
    if let Some(f) = reg.side().audit {
        let end = match outcome {
            Ok(()) => "done".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        f(&format!("shares.ui.{call}"), &format!("{who} via the UI program: {what} {end}"));
    }
}

impl SharesObj {
    /// The manager of the person signed in on this connection, when `user` is that person.
    fn manager(&self, reg: &Registry<'_>, user: &str) -> Result<Arc<dyn SharedFolderMgr>, String> {
        let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))?;
        if me != user {
            return Err(format!("{me} is signed in on this connection and may not act as {user}"));
        }
        let admin = reg.role_of(&me)? == Role::Admin;
        let policy = reg.policy_of(&me)?;
        let sink = reg.side().audit;
        let who = me.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |event, detail| {
            if let Some(f) = &sink {
                f(event, &format!("{who} {detail}"));
            }
        });
        Ok((self.of.manager)(&me, admin, &policy, audit))
    }

    /// A change: the manager's answer, one audit line either way.
    fn change<T: serde::Serialize>(&self, reg: &Registry<'_>, call: &str, user: &str, what: &str, run: impl FnOnce(&dyn SharedFolderMgr) -> Result<T, String>) -> Result<Value, String> {
        let r = self.manager(reg, user).and_then(|m| run(&*m));
        audit_line(reg, call, user, what, &r.as_ref().map(|_| ()).map_err(Clone::clone));
        r.and_then(|v| ser(&v)).map(|v| if v.is_null() { json!(true) } else { v })
    }
}

impl Served for SharesObj {
    fn iface(&self) -> &'static str {
        "CoreShares"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "list" => de::<(String,)>(a).and_then(|(user,)| self.manager(reg, &user)).and_then(|m| ser(&m.list())),
            "get" => de::<(String, String)>(a).and_then(|(user, id)| self.manager(reg, &user).and_then(|m| ser(&m.get(&id)))),
            "tick" => de::<(String,)>(a).and_then(|(user,)| self.manager(reg, &user)).and_then(|m| {
                m.tick();
                ser(&true)
            }),
            // the Stop all of the page: the person's OWN running shares only (never another account's), counted from the manager the core built for them
            "running_total" => de::<(String,)>(a).and_then(|(user,)| self.manager(reg, &user)).and_then(|m| ser(&m.list().iter().filter(|s| s.running).count())),
            "stop_everything" => de::<(String,)>(a).and_then(|(user,)| {
                let r = self.manager(reg, &user).map(|m| {
                    let running: Vec<String> = m.list().into_iter().filter(|s| s.running).map(|s| s.cfg.id).collect();
                    for id in &running {
                        m.stop(id);
                    }
                    running.len()
                });
                let what = match &r {
                    Ok(n) => format!("{n} running share(s)"),
                    Err(_) => "all running shares".to_string(),
                };
                audit_line(reg, "stop_everything", &user, &what, &r.as_ref().map(|_| ()).map_err(Clone::clone));
                r.and_then(|n| ser(&n))
            }),
            "lan_addresses" =>de::<(String,)>(a).and_then(|(user,)| self.manager(reg, &user)).and_then(|_| ser(&(self.of.lan)())),
            "create" => de::<(String, Draft)>(a).and_then(|(user, d)| {
                let name = d.name.clone();
                self.change(reg, "create", &user, &format!("new share {name:?}"), |m| m.create(&d))
            }),
            "update" => de::<(String, String, Draft)>(a).and_then(|(user, id, d)| self.change(reg, "update", &user, &format!("share {id}"), |m| m.update(&id, &d))),
            "delete" => de::<(String, String)>(a).and_then(|(user, id)| self.change(reg, "delete", &user, &format!("share {id}"), |m| m.delete(&id))),
            "start" => de::<(String, String)>(a).and_then(|(user, id)| self.change(reg, "start", &user, &format!("share {id}"), |m| m.start(&id))),
            "stop" => de::<(String, String)>(a).and_then(|(user, id)| {
                self.change(reg, "stop", &user, &format!("share {id}"), |m| {
                    m.stop(&id);
                    Ok(true)
                })
            }),
            "new_token" => de::<(String, String)>(a).and_then(|(user, id)| self.change(reg, "new_token", &user, &format!("share {id}"), |m| m.new_token(&id))),
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// `SharedFolderMgr` of one person over the connection. A core that does not answer refuses every change in its words and lists nothing.
pub struct RemoteShares {
    rpc: Rpc,
    obj: u64,
    user: String,
}

impl Drop for RemoteShares {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

const NOT_HERE: &str = "unavailable: the core does not serve shared folders to this program";

impl RemoteShares {
    /// Ask the core for its shared-folder object, for `user`; `None` when it serves none (an older core).
    pub fn connect(rpc: &Rpc, user: &str) -> Option<Arc<RemoteShares>> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_shares", json!([])).ok()?;
        Some(Arc::new(RemoteShares { rpc: rpc.clone(), obj, user: user.to_string() }))
    }

    /// The UI's end of an object the core handed out (`obj`), for `user`.
    pub fn from_object(rpc: &Rpc, obj: u64, user: &str) -> Arc<RemoteShares> {
        Arc::new(RemoteShares { rpc: rpc.clone(), obj, user: user.to_string() })
    }

    /// The person this object acts for.
    pub fn user(&self) -> &str {
        &self.user
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, rest: Value) -> Result<T, String> {
        let mut args = vec![json!(self.user)];
        if let Value::Array(more) = rest {
            args.extend(more);
        }
        self.rpc.call::<T>(IFACE, self.obj, method, Value::Array(args))
    }

    /// How many of this person's shares run now, from the core; an error in words when the core could not be asked (never a quiet 0).
    pub fn running_total(&self) -> Result<usize, String> {
        self.ask::<usize>("running_total", json!([]))
    }

    /// Stop every running share of this person (the page's Stop all); how many ran. An error in words when the core did not do it.
    pub fn stop_everything(&self) -> Result<usize, String> {
        self.ask::<usize>("stop_everything", json!([]))
    }

    /// This machine's addresses on the local network (for the links), from the core.
    pub fn lan_addresses(&self) -> Vec<String> {
        self.ask::<Vec<String>>("lan_addresses", json!([])).unwrap_or_default()
    }
}

impl SharedFolderMgr for RemoteShares {
    fn create(&self, d: &Draft) -> Result<String, String> {
        self.ask("create", json!([d]))
    }
    fn create_package_drop(&self, _folder: &std::path::Path, _password: &str) -> Result<String, String> {
        Err(NOT_HERE.into())
    }
    fn update(&self, id: &str, d: &Draft) -> Result<(), String> {
        self.ask::<bool>("update", json!([id, d])).map(|_| ())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.ask::<bool>("delete", json!([id])).map(|_| ())
    }
    fn start(&self, id: &str) -> Result<(), String> {
        self.ask::<bool>("start", json!([id])).map(|_| ())
    }
    fn stop(&self, id: &str) {
        // the trait's stop cannot fail; a core that did not stop it leaves the share running, which the next list shows
        let _ = self.ask::<bool>("stop", json!([id]));
    }
    fn new_token(&self, id: &str) -> Result<(), String> {
        self.ask::<bool>("new_token", json!([id])).map(|_| ())
    }
    fn tick(&self) {
        let _ = self.ask::<bool>("tick", json!([]));
    }
    fn list(&self) -> Vec<ShareInfo> {
        self.ask::<Vec<ShareInfo>>("list", json!([])).unwrap_or_default()
    }
    fn get(&self, id: &str) -> Option<ShareCfg> {
        self.ask::<Option<ShareCfg>>("get", json!([id])).unwrap_or(None)
    }
}

fn log_failed(call: &str, why: &str) -> usize {
    eprintln!("iyakki-ui: shared folders {call}: the core did not answer: {why}");
    0
}

/// One `RemoteShares` per person, kept while the same person asks again (the page asks on every beat).
#[derive(Default)]
pub struct SharesCache(Mutex<Option<Arc<RemoteShares>>>);

impl SharesCache {
    /// The object for `user`, made on the first ask (and again for another person).
    pub fn of(&self, rpc: &Rpc, user: &str) -> Option<Arc<RemoteShares>> {
        let mut g = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(r) = g.as_ref().filter(|r| r.user == user) {
            return Some(r.clone());
        }
        let made = RemoteShares::connect(rpc, user)?;
        *g = Some(made.clone());
        Some(made)
    }

    /// Running shares of the last person's object. The host-probe trait answers a plain number, so a failure is written to the program's log
    /// in words (stderr) and counted as 0; it is never swallowed.
    pub fn running_total(&self) -> usize {
        self.last().map_or(0, |r| r.running_total().unwrap_or_else(|e| log_failed("running_total", &e)))
    }

    /// Stop all of the last person's object (see [`Self::running_total`] for how a failure is told).
    pub fn stop_everything(&self) -> usize {
        self.last().map_or(0, |r| r.stop_everything().unwrap_or_else(|e| log_failed("stop_everything", &e)))
    }

    fn last(&self) -> Option<Arc<RemoteShares>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The addresses from the last person's object (none before any share page asked).
    pub fn lan_addresses(&self) -> Vec<String> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        last.map(|r| r.lan_addresses()).unwrap_or_default()
    }
}

#[cfg(test)]
mod guard {
    #[test]
    fn every_call_of_the_manager_is_served_or_named_with_its_reason_and_has_a_rule_naming_the_person() {
        let methods = crate::served_firewall::guard_methods(include_str!("../../iyakki-agent-api/src/facets_s6b.rs"), "SharedFolderMgr");
        assert!(methods.len() >= 10, "{methods:?}");
        let mut have: Vec<&str> = super::SERVED.iter().copied().chain(super::CORE_ONLY.iter().map(|(n, _)| *n)).collect();
        let mut want: Vec<&str> = methods.iter().map(String::as_str).collect();
        have.sort_unstable();
        want.sort_unstable();
        assert_eq!(have, want, "a call that is neither served nor named would answer the quiet default unnoticed");
        assert!(super::CORE_ONLY.iter().all(|(_, why)| why.len() > 20), "a reason is a sentence");
        let this = include_str!("served_shares.rs");
        for m in super::SERVED {
            assert!(this.contains(&format!("\"{m}\" =>")), "{m} has no arm in the core's object");
            assert!(crate::served_auth::RULES.iter().any(|r| r.iface == "CoreShares" && &r.method == m && r.user == Some(0)), "CoreShares::{m} has no rule");
        }
    }
}
