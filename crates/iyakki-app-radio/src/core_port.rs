//! The core-backed RADIO port of the WASM tile (row F-SDK-232): the app's [`RadioPort`] over the tile's one door, `call("radio", method, json)`. The host checks the
//! manifest's capability (`radio`) before a call reaches the core; the core plays, pauses and stops the machine's own player for the signed-in person only, checks
//! the person's host policy before a station starts, keeps the person's own station list, answers the certificate question, searches the directory and writes the
//! audit lines. A search and the stop of a player in the way are *started* with one call and *asked for* with another, so no call waits: the same port works behind
//! the single door of a tile and in a browser. A host that does not know the domain refuses each call; the port then answers as a radio that is not there (nothing
//! plays, nothing is kept) and an add or a trust says so in words.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}`):
//!
//! * `state` → `{"state": RadioState}` (serde form of the facade's enum); `is_active`, `is_paused`, `resume`, `pause`, `allows_host` `{"host"}`, `addon_installed`,
//!   `url_needs_addon` `{"url"}`, `failure_needs_addon` `{"why"}` → `{"yes": bool}`; `volume` → `{"v": n}`; `set_volume` `{"v"}`; `levels` → `{"levels": [f32; 28]}`;
//! * `cert_problem` → `{"problem": CertProblem | null}`; `notice` → `{"text": string | null}`; `stop` `{}`; `play` `{"station": Station}`;
//! * `mine` → `{"stations": [Station]}`; `add` `{"name", "url"}` and `forget_trust` `{"name"}` → `{"station": Station}`; `remove` `{"name"}`; `trust`
//!   `{"base": Station, "problem": CertProblem}` → `{"station": Station}`;
//! * `search` `{"words"}`; `search_answer` → `{"answer": null | {"stations": [[name, url]], "note": string | null}}`; `search_cancel`;
//! * `holder` → `{"holder": null | {"says", "own_key": string | null, "outside": [pid, name] | null}}`; `stop_holder` `{"holder", "wait_secs"}`; `stop_answer` →
//!   `{"answer": null | {"ok": sentence} | {"err": sentence}}`;
//! * `languages` → `{"languages": [{"name", "stations": [[name, url]]}]}`; `audit` `{"action", "subject"}`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::radio::{CertProblem, Holder, Lang, RadioPort, RadioState, SearchAnswer, Station, BANDS};
use serde_json::{json, Value};

/// What a call that the core did not answer says.
const GONE: &str = "The radio is not available here.";

pub struct CoreRadio<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreRadio<S> {
    pub fn new(door: Shared<S>) -> CoreRadio<S> {
        CoreRadio { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("radio", method, &args).map_err(|e| if e.trim().is_empty() { GONE.to_string() } else { e })?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    fn yes(&mut self, method: &str, args: Value) -> bool {
        matches!(self.call(method, args), Ok(v) if v.get("yes").and_then(Value::as_bool) == Some(true))
    }

    fn tell(&mut self, method: &str, args: Value) {
        let _ = self.call(method, args);
    }
}

fn pairs(v: Option<&Value>) -> Vec<(String, String)> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()))).collect()).unwrap_or_default()
}

fn holder_json(h: &Holder) -> Value {
    json!({ "says": h.says, "own_key": h.own_key, "outside": h.outside.as_ref().map(|(p, n)| json!([p, n])) })
}

fn holder_of(v: &Value) -> Option<Holder> {
    if v.is_null() {
        return None;
    }
    Some(Holder {
        says: v.get("says").and_then(Value::as_str).unwrap_or_default().to_string(),
        own_key: v.get("own_key").and_then(Value::as_str).map(str::to_string),
        outside: v.get("outside").and_then(Value::as_array).and_then(|o| Some((o.first()?.as_u64()? as u32, o.get(1)?.as_str()?.to_string()))),
    })
}

fn station_of(v: &Value) -> Result<Station, String> {
    serde_json::from_value(v.get("station").cloned().unwrap_or(Value::Null)).map_err(|_| GONE.to_string())
}

impl<S: Source> RadioPort for CoreRadio<S> {
    fn state(&mut self) -> RadioState {
        self.call("state", json!({})).ok().and_then(|v| serde_json::from_value(v.get("state").cloned()?).ok()).unwrap_or(RadioState::Idle)
    }
    fn is_active(&mut self) -> bool {
        self.yes("is_active", json!({}))
    }
    fn is_paused(&mut self) -> bool {
        self.yes("is_paused", json!({}))
    }
    fn cert_problem(&mut self) -> Option<CertProblem> {
        self.call("cert_problem", json!({})).ok().and_then(|v| serde_json::from_value(v.get("problem").cloned()?).ok())
    }
    fn volume(&mut self) -> u8 {
        self.call("volume", json!({})).ok().and_then(|v| v.get("v").and_then(Value::as_u64)).unwrap_or(0).min(100) as u8
    }
    fn set_volume(&mut self, v: u8) {
        self.tell("set_volume", json!({ "v": v }));
    }
    fn levels(&mut self) -> [f32; BANDS] {
        let mut out = [0.0; BANDS];
        if let Ok(v) = self.call("levels", json!({})) {
            for (o, l) in out.iter_mut().zip(v.get("levels").and_then(Value::as_array).into_iter().flatten()) {
                *o = l.as_f64().unwrap_or(0.0) as f32;
            }
        }
        out
    }
    fn resume(&mut self) -> bool {
        self.yes("resume", json!({}))
    }
    fn pause(&mut self) -> bool {
        self.yes("pause", json!({}))
    }
    fn stop(&mut self) {
        self.tell("stop", json!({}));
    }
    fn play(&mut self, station: &Station) {
        self.tell("play", json!({ "station": station }));
    }
    fn notice(&mut self) -> Option<String> {
        self.call("notice", json!({})).ok().and_then(|v| v.get("text").and_then(Value::as_str).map(str::to_string))
    }
    fn allows_host(&mut self, host: &str) -> bool {
        self.yes("allows_host", json!({ "host": host }))
    }
    fn mine(&mut self) -> Vec<Station> {
        self.call("mine", json!({})).ok().and_then(|v| serde_json::from_value(v.get("stations").cloned()?).ok()).unwrap_or_default()
    }
    fn add(&mut self, name: &str, url: &str) -> Result<Station, String> {
        station_of(&self.call("add", json!({ "name": name, "url": url }))?)
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.call("remove", json!({ "name": name })).map(|_| ())
    }
    fn trust(&mut self, base: &Station, problem: &CertProblem) -> Result<Station, String> {
        station_of(&self.call("trust", json!({ "base": base, "problem": problem }))?)
    }
    fn forget_trust(&mut self, name: &str) -> Result<Station, String> {
        station_of(&self.call("forget_trust", json!({ "name": name }))?)
    }
    fn search(&mut self, words: &str) {
        self.tell("search", json!({ "words": words }));
    }
    fn search_answer(&mut self) -> Option<SearchAnswer> {
        let v = self.call("search_answer", json!({})).ok()?;
        let a = v.get("answer").filter(|a| a.is_object())?;
        Some((pairs(a.get("stations")), a.get("note").and_then(Value::as_str).map(str::to_string)))
    }
    fn search_cancel(&mut self) {
        self.tell("search_cancel", json!({}));
    }
    fn addon_installed(&mut self) -> bool {
        // a core that does not answer has no add-on to offer: the app then does not tell the person to install what it cannot check
        match self.call("addon_installed", json!({})) {
            Ok(v) => v.get("yes").and_then(Value::as_bool).unwrap_or(true),
            Err(_) => true,
        }
    }
    fn addon_installer(&mut self) -> (String, String) {
        // a core that does not know the call (an older one) leaves the default: the media tools of the Store's Setup page
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        match self.call("addon_installer", json!({})) {
            Ok(v) => match (text(&v, "route"), text(&v, "item")) {
                (Some(r), Some(i)) => (r, i),
                _ => ("quickinstall".to_string(), "ffmpeg".to_string()),
            },
            Err(_) => ("quickinstall".to_string(), "ffmpeg".to_string()),
        }
    }
    fn url_needs_addon(&mut self, url: &str) -> bool {
        self.yes("url_needs_addon", json!({ "url": url }))
    }
    fn failure_needs_addon(&mut self, why: &str) -> bool {
        self.yes("failure_needs_addon", json!({ "why": why }))
    }
    fn holder(&mut self) -> Option<Holder> {
        self.call("holder", json!({})).ok().and_then(|v| holder_of(v.get("holder")?))
    }
    fn stop_holder(&mut self, holder: &Holder, wait_secs: u64) {
        self.tell("stop_holder", json!({ "holder": holder_json(holder), "wait_secs": wait_secs }));
    }
    fn stop_answer(&mut self) -> Option<Result<String, String>> {
        let v = self.call("stop_answer", json!({})).ok()?;
        let a = v.get("answer").filter(|a| a.is_object())?;
        match (a.get("ok").and_then(Value::as_str), a.get("err").and_then(Value::as_str)) {
            (Some(ok), _) => Some(Ok(ok.to_string())),
            (None, Some(err)) => Some(Err(err.to_string())),
            _ => None,
        }
    }
    fn languages(&mut self) -> Vec<Lang> {
        self.call("languages", json!({}))
            .ok()
            .and_then(|v| v.get("languages").and_then(Value::as_array).cloned())
            .map(|a| a.iter().map(|l| Lang { name: l.get("name").and_then(Value::as_str).unwrap_or_default().to_string(), stations: pairs(l.get("stations")) }).collect())
            .unwrap_or_default()
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.tell("audit", json!({ "action": action, "subject": subject }));
    }
}
