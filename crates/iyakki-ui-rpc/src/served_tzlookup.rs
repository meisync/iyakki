//! The time zone lookup over the UI socket (F-SDK-7492, KI-3916). Settings > Time > Detect now and the shell's first-start zone ask call
//! `b0().tz_refresh_in_background(force, on_change)`; the program's proxy did not carry it, so it answered the trait default `false` and the page said
//! "A lookup is already running." for ever. A closure cannot cross the socket, so the lookup is two calls on the core's `B0Services` object:
//! `tz_lookup_start(force) -> bool` and `tz_lookup_result() -> Option<String>`. The proxy starts the lookup, then a small thread of the program polls the
//! result every 500 ms for at most 60 s and tells `on_change` the zone once (the program sets its own chosen zone from it).
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused in words.
//! * Rights: looking the zone up needs no administrator right. Writing the zone setting is what it was before the split: the core's own lookup writes it,
//!   and only while "Detect automatically" is on (the screen cannot name a zone; the core only applies a name its own zone files know).
//! * The answer of `tz_lookup_result` is a list of zero or one zone on the wire (a bare `None` is JSON null, which the socket cannot answer).
//! * What the screen names: a yes/no choice (`force`). Nothing else crosses; the services asked (ipapi.co, then worldtimeapi.org) are the core's.
//! * The lookup runs in the core with its own time limit (`tzdetect::LOOKUP_TIMEOUT`), so one hung service never keeps "a lookup is running" for ever.
//! * Audit: `tz.lookup-start` with the account, only when a lookup started (a "not started" answer is not written, F-PERF-06); `tz.lookup-result` when a zone was handed over (never the zone, an address or a name of a service).

// the names `s_<Trait>_<fn>` and `c_<Trait>_<fn>` are the generator's (dist/split/gen_rpc.py), not Rust's snake case
#![allow(non_snake_case)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_agent_api::B0Services;
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{de, ser, Registry, RemoteB0Services, Rpc};

const IFACE: &str = "B0Services";
/// How often the program asks the core whether the zone was found.
const POLL_EVERY: Duration = Duration::from_millis(500);
/// How long the program keeps asking after a start (the core's own limit is shorter).
const POLL_FOR: Duration = Duration::from_secs(60);

fn acting(reg: &Registry<'_>) -> Result<String, String> {
    reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))
}

fn audit(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("tz.{call}"), &format!("{who} via the UI program: {what}"));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// F-PERF-06: what the audit says about a start. The program asks every few seconds and nearly every answer is "not started" (automatic is off, one is running or it is not
/// due): that is no event, and an audit line is a hash-chained disk append (a write on an idle machine). Only a start is written. To remove: this function and its use.
pub(crate) fn lookup_start_audit(started: bool) -> Option<&'static str> {
    started.then_some("started")
}

pub(crate) fn s_B0Services_tz_lookup_start(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    let (force,): (bool,) = de(a)?;
    let started = t.tz_lookup_start(force);
    if let Some(what) = lookup_start_audit(started) {
        audit(reg, "lookup-start", &me, what);
    }
    ser(&started)
}

pub(crate) fn s_B0Services_tz_lookup_result(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    let found = t.tz_lookup_result();
    if found.is_some() {
        audit(reg, "lookup-result", &me, "a zone was handed over");
    }
    // a list of zero or one: a bare `None` would be JSON null, which the socket answers as "neither a result nor an error"
    ser(&found.into_iter().collect::<Vec<String>>())
}

/// The closure of the page cannot cross: a raw call is refused by name and told which two calls to make.
pub(crate) fn s_B0Services_tz_refresh_in_background(_t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    acting(reg)?;
    Err("tz_refresh_in_background takes a closure, which cannot cross the socket: call tz_lookup_start and then tz_lookup_result".to_string())
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The proxy of `tz_refresh_in_background`: start the lookup in the core; when it started, a thread of the program polls for the zone and tells `on_change`.
pub(crate) fn c_B0Services_tz_refresh_in_background(s: &RemoteB0Services, force: bool, on_change: Arc<dyn Fn(&str) + Send + Sync>) -> bool {
    let started = s.rpc.call::<bool>(IFACE, s.obj, "tz_lookup_start", json!([force])).unwrap_or(false);
    if started {
        watch(s.rpc.clone(), on_change);
    }
    started
}

pub(crate) fn c_B0Services_tz_lookup_start(s: &RemoteB0Services, force: bool) -> bool {
    s.rpc.call::<bool>(IFACE, s.obj, "tz_lookup_start", json!([force])).unwrap_or(false)
}

pub(crate) fn c_B0Services_tz_lookup_result(s: &RemoteB0Services) -> Option<String> {
    s.rpc.call::<Vec<String>>(IFACE, s.obj, "tz_lookup_result", json!([])).ok().and_then(|v| v.into_iter().next())
}

/// The page's `b0()` handle is dropped as soon as the call returns, so the watching thread asks the core for an object of its own and gives it back at the end.
fn watch(rpc: Rpc, on_change: Arc<dyn Fn(&str) + Send + Sync>) {
    let _ = std::thread::Builder::new().name("iyakki-tzpoll".into()).spawn(move || {
        let Ok(obj) = rpc.call::<u64>("ServicesHandle", 0, "b0", json!([])) else { return };
        poll_zone(&|| rpc.call::<Vec<String>>(IFACE, obj, "tz_lookup_result", json!([])).map(|v| v.into_iter().next()), &|z| on_change(z), POLL_EVERY, POLL_FOR);
        rpc.release(obj);
    });
}

/// Ask `poll` every `every` for at most `max`; the first zone it gives is told to `on_change` once. A poll that fails ends the watch.
pub(crate) fn poll_zone(poll: &dyn Fn() -> Result<Option<String>, String>, on_change: &dyn Fn(&str), every: Duration, max: Duration) {
    let end = Instant::now() + max;
    loop {
        match poll() {
            Ok(Some(zone)) => return on_change(&zone),
            Ok(None) => {}
            Err(_) => return,
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(every.min(left));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const TICK: Duration = Duration::from_millis(2);

    #[test]
    fn the_zone_the_core_found_is_told_to_on_change_once_and_the_watch_ends() {
        let asked = Cell::new(0u32);
        let told = RefCell::new(Vec::new());
        let poll = || {
            asked.set(asked.get() + 1);
            Ok(if asked.get() == 3 { Some("Asia/Kolkata".to_string()) } else { None })
        };
        poll_zone(&poll, &|z| told.borrow_mut().push(z.to_string()), TICK, Duration::from_secs(5));
        assert_eq!(*told.borrow(), vec!["Asia/Kolkata".to_string()]);
        assert_eq!(asked.get(), 3, "the watch went on after the answer");
    }

    #[test]
    fn no_answer_in_the_time_allowed_ends_without_a_call_to_on_change_and_without_a_hang() {
        let asked = Cell::new(0u32);
        let told = Cell::new(0u32);
        poll_zone(&|| { asked.set(asked.get() + 1); Ok(None) }, &|_| told.set(told.get() + 1), TICK, Duration::from_millis(60));
        assert_eq!(told.get(), 0);
        assert!(asked.get() >= 2, "it asked only {} time(s)", asked.get());
        // the watch came back (a watch that never ends would hang this test): it ended on its own deadline
    }

    #[test]
    fn a_failed_poll_ends_the_watch_at_once() {
        let asked = Cell::new(0u32);
        let told = Cell::new(0u32);
        poll_zone(&|| { asked.set(asked.get() + 1); Err("the core went away".to_string()) }, &|_| told.set(told.get() + 1), TICK, Duration::from_secs(5));
        assert_eq!((asked.get(), told.get()), (1, 0));
    }
}

#[cfg(test)]
mod perf_tests {
    #[test]
    fn only_a_lookup_that_started_is_audited_not_every_no() {
        assert_eq!(super::lookup_start_audit(true), Some("started"));
        assert_eq!(super::lookup_start_audit(false), None, "a start that did not happen is not an event: nothing is written for it");
    }
}
