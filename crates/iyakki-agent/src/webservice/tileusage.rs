//! The `usage` domain of the browser tile host (F-SDK-2360): what the USAGE tile (`iyakki-app-usage`, wire in `iyakki-sdk-tile`'s `CoreUsage`) asks of the core:
//! `can_see_everyone` (`{"all": bool}`) and `series` (`{"range": "day|week|month|months|year", "scope": "mine|everyone"}`) answered from the machine's usage log in
//! its time zone. A person's own numbers are always allowed; everyone's need the settings permission, and the refusal is in words (`{"error": "not allowed ..."}`).

use iyakki_tile_api::usage::{Range, Series};
use serde_json::{json, Value};

/// The usage log for one signed-in person.
pub trait UsageHost: Send + Sync {
    /// The person may see everyone's usage (the settings permission).
    fn can_see_everyone(&self) -> bool;
    /// The chart data for `range`: the person's own, or everyone's (`everyone`); the caller has already checked the right.
    fn series(&self, range: Range, everyone: bool) -> Result<Series, String>;
}

/// A machine that keeps no usage log to show.
pub struct NoUsageHost;

impl UsageHost for NoUsageHost {
    fn can_see_everyone(&self) -> bool {
        false
    }
    fn series(&self, _range: Range, _everyone: bool) -> Result<Series, String> {
        Err("this machine keeps no usage log to show".into())
    }
}

fn range_of(s: &str) -> Option<Range> {
    Some(match s {
        "day" => Range::Day,
        "week" => Range::Week,
        "month" => Range::Month,
        "months" => Range::Months,
        "year" => Range::Year,
        _ => return None,
    })
}

/// Answer one call of the tile; the text is the JSON `CoreUsage` decodes.
pub fn call(host: &dyn UsageHost, method: &str, json: &str) -> Result<String, String> {
    let a: Value = serde_json::from_str(json).map_err(|_| "the arguments are not JSON".to_string())?;
    match method {
        "can_see_everyone" => Ok(json!({ "all": host.can_see_everyone() }).to_string()),
        "series" => {
            let range = range_of(a["range"].as_str().unwrap_or("")).ok_or("the range is day, week, month, months or year")?;
            let everyone = match a["scope"].as_str().unwrap_or("mine") {
                "mine" => false,
                "everyone" => true,
                _ => return Err("the scope is mine or everyone".into()),
            };
            if everyone && !host.can_see_everyone() {
                return Ok(json!({ "error": "not allowed: everyone's usage needs the settings permission" }).to_string());
            }
            match host.series(range, everyone) {
                Ok(s) => Ok(json!({
                    "models": s.models, "totals": s.totals, "input": s.input, "output": s.output, "calls": s.calls,
                    "buckets": s.buckets.iter().map(|b| json!({ "label": b.label, "full": b.full, "by_model": b.by_model, "input": b.input, "output": b.output, "calls": b.calls })).collect::<Vec<_>>(),
                })
                .to_string()),
                Err(e) => Ok(json!({ "error": e }).to_string()),
            }
        }
        _ => Err("unknown method".into()),
    }
}

#[cfg(test)]
pub(crate) mod scripted {
    use super::*;
    use iyakki_tile_api::usage::Bucket;
    use std::sync::Mutex;

    /// A person with a tiny log: one bucket, twice the numbers for everyone; keeps what it was asked.
    pub struct ScriptedUsage {
        pub all: bool,
        pub asked: Mutex<Vec<(Range, bool)>>,
    }
    impl Default for ScriptedUsage {
        fn default() -> Self {
            ScriptedUsage { all: true, asked: Mutex::new(vec![]) }
        }
    }
    impl UsageHost for ScriptedUsage {
        fn can_see_everyone(&self) -> bool {
            self.all
        }
        fn series(&self, range: Range, everyone: bool) -> Result<Series, String> {
            self.asked.lock().unwrap().push((range, everyone));
            let k = if everyone { 2 } else { 1 };
            let n = if range == Range::Week { 7 } else { 24 };
            let buckets = (0..n)
                .map(|i| Bucket { label: format!("b{i}"), full: format!("bucket {i}"), start: 0, end: 0, by_model: vec![if i == n - 1 { 1000 * k } else { 0 }, 0], input: if i == n - 1 { 700 * k } else { 0 }, output: if i == n - 1 { 300 * k } else { 0 }, calls: if i == n - 1 { k } else { 0 } })
                .collect();
            Ok(Series { models: vec!["qwen3:8b".into(), "llama3.2".into()], buckets, totals: vec![1000 * k, 0], input: 700 * k, output: 300 * k, calls: k })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::scripted::ScriptedUsage;
    use super::*;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn the_switch_and_the_series_are_answered_in_the_wire_the_tile_reads() {
        let h = ScriptedUsage::default();
        assert_eq!(j(call(&h, "can_see_everyone", "{}"))["all"], true);
        let s = j(call(&h, "series", r#"{"range":"week","scope":"mine"}"#));
        assert_eq!((s["buckets"].as_array().unwrap().len(), s["totals"][0].as_u64(), s["calls"].as_u64(), s["models"][0].as_str()), (7, Some(1000), Some(1), Some("qwen3:8b")));
        assert_eq!(s["buckets"][6]["by_model"][0], 1000);
        let e = j(call(&h, "series", r#"{"range":"day","scope":"everyone"}"#));
        assert_eq!((e["buckets"].as_array().unwrap().len(), e["totals"][0].as_u64()), (24, Some(2000)));
        assert_eq!(*h.asked.lock().unwrap(), vec![(Range::Week, false), (Range::Day, true)]);
    }

    #[test]
    fn everyones_usage_is_refused_in_words_before_the_log_is_read_and_a_machine_without_a_log_says_so() {
        let h = ScriptedUsage { all: false, ..Default::default() };
        assert_eq!(j(call(&h, "can_see_everyone", "{}"))["all"], false);
        let e = j(call(&h, "series", r#"{"range":"week","scope":"everyone"}"#));
        assert!(e["error"].as_str().unwrap().contains("not allowed"), "{e}");
        assert!(h.asked.lock().unwrap().is_empty(), "the log was not read");
        assert!(j(call(&NoUsageHost, "series", r#"{"range":"week","scope":"mine"}"#))["error"].as_str().unwrap().contains("no usage log"));
    }

    #[test]
    fn bad_arguments_are_refused() {
        let h = ScriptedUsage::default();
        assert!(call(&h, "series", r#"{"range":"decade"}"#).is_err());
        assert!(call(&h, "series", r#"{"range":"day","scope":"them"}"#).is_err());
        assert!(call(&h, "series", "nope").is_err());
        assert!(call(&h, "nope", "{}").is_err());
    }
}
