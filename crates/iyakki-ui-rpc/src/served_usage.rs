//! The usage log over the UI socket (KI-28000, KI-21700, KI-27002). `ServicesFacetB4::usage_source` hands out a live object of the core (the usage log), so it
//! was listed as not served, the UI program kept the trait's default (none) and USAGE said "The usage numbers are not available now." on every machine.
//!
//! The log stays in the core. The program holds a small source of its own that asks the core for one range at a time:
//!
//! * `usage_source("open", ..)`: the core answers a handle (the facet itself, kept for this connection) when it has a usage log, and says so in words when it
//!   has none; the program's source owns the handle, so it goes on answering after the facet it came from is let go;
//! * `usage_source("series", range, everyone)`: the numbers of a range (`Day`, `Week`, `Month`, `3 months`, `Year`).
//!
//! The rules (the program's own words are not trusted):
//! * Who: the numbers are those of the account signed in on the connection. The program sends NO name; nobody signed in is refused.
//! * Everyone's numbers: only for an account that may manage the settings (read from the core's accounts), the rule the screen itself applies.
//! * The clock is the core's own (`UsageSource::now_unix` of the log); the program's `now` does not cross.
//! * Audit: none; the calls only read counts and model names, never a prompt or an answer.
//! * A call that fails (an older core, a refusal) is an empty range in the program: the source's trait has no way to say more.

#![allow(non_snake_case)] // the generator names the hand-written entry points c_<Trait>_<method> and s_<Trait>_<method>
use std::sync::Arc;

use iyakki_tile_api::usage::{Bucket, Range, Series, UsageSource};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{de, ser, Obj, Registry};

/// A range's buckets hold at most a few dozen entries; a longer answer is not the usage log's.
const MAX_BUCKETS: usize = 400;

#[derive(Serialize, Deserialize)]
struct WireBucket {
    label: String,
    full: String,
    start: i64,
    end: i64,
    by_model: Vec<u64>,
    input: u64,
    output: u64,
    calls: u64,
}

/// [`Series`] as it crosses the socket.
#[derive(Serialize, Deserialize)]
struct WireSeries {
    models: Vec<String>,
    buckets: Vec<WireBucket>,
    totals: Vec<u64>,
    input: u64,
    output: u64,
    calls: u64,
}

impl From<Series> for WireSeries {
    fn from(s: Series) -> Self {
        let buckets = s.buckets.into_iter().map(|b| WireBucket { label: b.label, full: b.full, start: b.start, end: b.end, by_model: b.by_model, input: b.input, output: b.output, calls: b.calls }).collect();
        WireSeries { models: s.models, buckets, totals: s.totals, input: s.input, output: s.output, calls: s.calls }
    }
}

impl From<WireSeries> for Series {
    fn from(s: WireSeries) -> Self {
        let buckets = s.buckets.into_iter().take(MAX_BUCKETS).map(|b| Bucket { label: b.label, full: b.full, start: b.start, end: b.end, by_model: b.by_model, input: b.input, output: b.output, calls: b.calls }).collect();
        Series { models: s.models, buckets, totals: s.totals, input: s.input, output: s.output, calls: s.calls }
    }
}

fn nothing() -> Series {
    Series { models: Vec::new(), buckets: Vec::new(), totals: Vec::new(), input: 0, output: 0, calls: 0 }
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// The program's source: a handle of the core's facet that it owns (released when the source is dropped).
struct RemoteUsage {
    facet: crate::RemoteServicesFacetB4,
}

impl UsageSource for RemoteUsage {
    fn now_unix(&self) -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
    }
    fn series(&self, range: Range, _now_unix: i64, user: Option<&str>) -> Series {
        self.facet.rpc.call::<WireSeries>("ServicesFacetB4", self.facet.obj, "usage_source", json!(["series", range.label(), user.is_none()])).map(Series::from).unwrap_or_else(|_| nothing())
    }
}

pub(crate) fn c_ServicesFacetB4_usage_source(s: &crate::RemoteServicesFacetB4) -> Option<Arc<dyn UsageSource>> {
    let id = s.rpc.call::<Result<u64, String>>("ServicesFacetB4", s.obj, "usage_source", json!(["open", "", false])).ok()?.ok()?;
    Some(Arc::new(RemoteUsage { facet: crate::RemoteServicesFacetB4::new(s.rpc.clone(), id) }))
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

pub(crate) fn s_ServicesFacetB4_usage_source(t: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (what, range, everyone): (String, String, bool) = de(a)?;
    let src = t.usage_source();
    if what == "open" {
        // the reason stays an answer of the call (not a transport error): the program then has no source and says the numbers are not available
        return match src {
            Some(_) => ser(&Ok::<u64, String>(reg.add(Obj::ServicesFacetB4(t.clone())))),
            None => ser(&Err::<u64, String>("this core has no usage log".into())),
        };
    }
    if what != "series" {
        return Err(format!("{NOT_SERVED}: the usage log answers open and series"));
    }
    let src = src.ok_or_else(|| format!("{NOT_SERVED}: this core has no usage log"))?;
    let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))?;
    let range = Range::ALL.into_iter().find(|r| r.label() == range).ok_or_else(|| "the range is Day, Week, Month, 3 months or Year".to_string())?;
    if everyone && !reg.admin_of(&me)? {
        return Err(format!("{me} may not see everyone's usage"));
    }
    let s = src.series(range, src.now_unix(), if everyone { None } else { Some(me.as_str()) });
    ser(&WireSeries::from(s))
}
