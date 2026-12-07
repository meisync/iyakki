//! The `radio` domain of the browser tile host (F-SDK-232): what the RADIO tile (`iyakki-app-radio`, the wire is written in its `core_port.rs`) asks of the core,
//! answered over the SDK's `RadioPort`: the machine's one internet-radio player (play, pause, stop, volume, the levels), the person's own station list and its
//! certificate pins, the directory search and the stop of a player that holds the speaker (each started by one call and answered by another, so no call waits), the
//! built-in lists by language and the audit lines. The real port is [`ServicesRadio`], over the same player, station store, search, speaker registry and add-on checks
//! as the shell's RADIO tile; it checks the person's host policy before a station starts, as the shell's does.

use super::tiledomain::{args, clean, lock, num, text, TileDomain};
use crate::services::Services;
use iyakki_sec::policy::Policy;
use iyakki_shared::soundhold::{Found, HoldRegistry, Who};
use iyakki_ui_sdk::radio::{CertProblem, Holder, Lang, RadioPort, RadioState, SearchAnswer, Station, BANDS};
use serde_json::{json, Value};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// The audit actions the tile may write: the lines the radio screen itself writes.
fn audit_action_ok(a: &str) -> bool {
    a.starts_with("radio.") && a.len() <= 40
}

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

fn yes(b: bool) -> String {
    json!({ "yes": b }).to_string()
}

fn pairs_json(p: &[(String, String)]) -> Value {
    Value::Array(p.iter().map(|(a, b)| json!([a, b])).collect())
}

fn holder_json(h: &Holder) -> Value {
    json!({ "says": h.says, "own_key": h.own_key, "outside": h.outside.as_ref().map(|(p, n)| json!([p, n])) })
}

fn holder_of(v: &Value) -> Holder {
    Holder {
        says: text(v, "says").to_string(),
        own_key: v.get("own_key").and_then(Value::as_str).map(str::to_string),
        outside: v.get("outside").and_then(Value::as_array).and_then(|o| Some((o.first()?.as_u64()? as u32, o.get(1)?.as_str()?.to_string()))),
    }
}

fn station_reply(r: Result<Station, String>) -> String {
    match r {
        Ok(s) => json!({ "station": s }).to_string(),
        Err(e) => failed(e),
    }
}

/// Run one call of the tile on a port; the text is the JSON `CoreRadio` decodes. A refusal is `{"error": "..."}`.
pub fn call_on(port: &mut dyn RadioPort, method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "state" => json!({ "state": port.state() }).to_string(),
        "is_active" => yes(port.is_active()),
        "is_paused" => yes(port.is_paused()),
        "cert_problem" => json!({ "problem": port.cert_problem() }).to_string(),
        "volume" => json!({ "v": port.volume() }).to_string(),
        "set_volume" => {
            port.set_volume(num(&a, "v").min(100) as u8);
            json!({}).to_string()
        }
        "levels" => json!({ "levels": port.levels().to_vec() }).to_string(),
        "resume" => yes(port.resume()),
        "pause" => yes(port.pause()),
        "stop" => {
            port.stop();
            json!({}).to_string()
        }
        "play" => match serde_json::from_value::<Station>(a.get("station").cloned().unwrap_or(Value::Null)) {
            Ok(s) => {
                port.play(&s);
                json!({}).to_string()
            }
            Err(_) => failed("that is not a station".into()),
        },
        "notice" => json!({ "text": port.notice() }).to_string(),
        "allows_host" => yes(port.allows_host(text(&a, "host"))),
        "mine" => json!({ "stations": port.mine() }).to_string(),
        "add" => station_reply(port.add(text(&a, "name"), text(&a, "url"))),
        "remove" => match port.remove(text(&a, "name")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => failed(e),
        },
        "trust" => match (serde_json::from_value::<Station>(a.get("base").cloned().unwrap_or(Value::Null)), serde_json::from_value::<CertProblem>(a.get("problem").cloned().unwrap_or(Value::Null))) {
            (Ok(base), Ok(problem)) => station_reply(port.trust(&base, &problem)),
            _ => failed("that is not a station with a certificate".into()),
        },
        "forget_trust" => station_reply(port.forget_trust(text(&a, "name"))),
        "search" => {
            port.search(text(&a, "words"));
            json!({}).to_string()
        }
        "search_answer" => match port.search_answer() {
            Some((found, note)) => json!({ "answer": { "stations": pairs_json(&found), "note": note } }).to_string(),
            None => json!({ "answer": null }).to_string(),
        },
        "search_cancel" => {
            port.search_cancel();
            json!({}).to_string()
        }
        "addon_installed" => yes(port.addon_installed()),
        "addon_installer" => {
            let (route, item) = port.addon_installer();
            json!({ "route": route, "item": item }).to_string()
        }
        "url_needs_addon" => yes(port.url_needs_addon(text(&a, "url"))),
        "failure_needs_addon" => yes(port.failure_needs_addon(text(&a, "why"))),
        "holder" => json!({ "holder": port.holder().map(|h| holder_json(&h)) }).to_string(),
        "stop_holder" => {
            port.stop_holder(&holder_of(a.get("holder").unwrap_or(&Value::Null)), num(&a, "wait_secs").min(60));
            json!({}).to_string()
        }
        "stop_answer" => match port.stop_answer() {
            Some(Ok(s)) => json!({ "answer": { "ok": s } }).to_string(),
            Some(Err(e)) => json!({ "answer": { "err": e } }).to_string(),
            None => json!({ "answer": null }).to_string(),
        },
        "languages" => json!({ "languages": port.languages().iter().map(|l| json!({ "name": l.name, "stations": pairs_json(&l.stations) })).collect::<Vec<_>>() }).to_string(),
        "audit" => {
            let action = clean(text(&a, "action"));
            if !audit_action_ok(&action) {
                return Ok(failed("that is not a line the radio writes".into()));
            }
            port.audit(&action, &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's RADIO domain over a port.
pub struct RadioDomain(Mutex<Box<dyn RadioPort + Send>>);

impl RadioDomain {
    pub fn new(port: Box<dyn RadioPort + Send>) -> RadioDomain {
        RadioDomain(Mutex::new(port))
    }
}

impl TileDomain for RadioDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}

fn holder_from(f: &Found) -> Holder {
    match &f.who {
        Who::Own(k) => Holder { says: f.says.clone(), own_key: Some(k.clone()), outside: None },
        Who::Outside { pid, name } => Holder { says: f.says.clone(), own_key: None, outside: Some((*pid, name.clone())) },
    }
}

fn found_of(h: &Holder) -> Found {
    let who = match (&h.own_key, &h.outside) {
        (Some(k), _) => Who::Own(k.clone()),
        (None, Some((pid, name))) => Who::Outside { pid: *pid, name: name.clone() },
        _ => Who::Own(String::new()),
    };
    Found { who, says: h.says.clone() }
}

/// The machine's radio for the signed-in person: the one player of the system, the person's station files, the directory search, the speaker registry and the audit
/// log. The same calls as the shell's RADIO port (`CoreRadioPort` over `CxPort`, in `iyakki-apps`), which the agent cannot name.
pub struct ServicesRadio {
    svc: Arc<Services>,
    user: String,
    policy: Policy,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    search: Option<Receiver<SearchAnswer>>,
    stop: Option<Receiver<Result<String, String>>>,
}

impl ServicesRadio {
    pub fn new(svc: Arc<Services>, user: &str, policy: Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesRadio {
        ServicesRadio { svc, user: user.to_string(), policy, audit, search: None, stop: None }
    }

    fn store(&self) -> Result<Arc<dyn iyakki_agent_api::RadioStations>, String> {
        self.svc.b5().radio_stations(&self.user).ok_or_else(|| "this machine keeps no station list".to_string())
    }
}

impl RadioPort for ServicesRadio {
    fn state(&mut self) -> RadioState {
        self.svc.radio.state()
    }
    fn is_active(&mut self) -> bool {
        self.svc.radio.is_active()
    }
    fn is_paused(&mut self) -> bool {
        self.svc.radio.is_paused()
    }
    fn cert_problem(&mut self) -> Option<CertProblem> {
        self.svc.radio.cert_problem()
    }
    fn volume(&mut self) -> u8 {
        self.svc.radio.volume()
    }
    fn set_volume(&mut self, v: u8) {
        self.svc.radio.set_volume(v)
    }
    fn levels(&mut self) -> [f32; BANDS] {
        self.svc.radio.levels()
    }
    fn resume(&mut self) -> bool {
        self.svc.radio.resume()
    }
    fn pause(&mut self) -> bool {
        self.svc.radio.pause()
    }
    fn stop(&mut self) {
        self.svc.radio.stop()
    }
    fn play(&mut self, station: &Station) {
        let policy = self.policy.clone();
        let allow: Arc<dyn Fn(&str) -> bool + Send + Sync> = Arc::new(move |h| policy.allows_host(h));
        // the radio may move on within the person's own list, or the preset list that holds this station
        let mine = self.mine();
        let list = if mine.iter().any(|s| s.url == station.url) {
            mine
        } else {
            self.languages().iter().map(|l| l.stations.clone()).find(|st| st.iter().any(|(_, u)| *u == station.url)).map(|st| st.iter().map(|(n, u)| Station::new(n, u)).collect()).unwrap_or_default()
        };
        let audit = self.audit.clone();
        let around = iyakki_tile_api::radio::Around { list, audit: Some(Arc::new(move |action, subject| audit(action, subject))) };
        self.svc.radio.play_in(station, allow, &self.svc.voice_settings().play_cmd, around);
    }
    fn notice(&mut self) -> Option<String> {
        self.svc.radio.notice()
    }
    fn allows_host(&mut self, host: &str) -> bool {
        self.policy.allows_host(host)
    }
    fn mine(&mut self) -> Vec<Station> {
        self.store().map(|s| s.list()).unwrap_or_default()
    }
    fn add(&mut self, name: &str, url: &str) -> Result<Station, String> {
        self.store()?.add(name, url)
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.store()?.remove(name)
    }
    fn trust(&mut self, base: &Station, problem: &CertProblem) -> Result<Station, String> {
        self.store()?.trust(base, problem)
    }
    fn forget_trust(&mut self, name: &str) -> Result<Station, String> {
        self.store()?.forget_trust(name)
    }
    fn search(&mut self, words: &str) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (svc, policy, user, q) = (self.svc.clone(), self.policy.clone(), self.user.clone(), words.to_string());
        let spawned = std::thread::Builder::new().name("iyakki-radio-search".into()).spawn(move || {
            let _ = tx.send(svc.b5().radio_search(&policy, &user, &q, 60));
        });
        self.search = spawned.ok().map(|_| rx);
    }
    fn search_answer(&mut self) -> Option<SearchAnswer> {
        let rx = self.search.as_ref()?;
        match rx.try_recv() {
            Ok(a) => {
                self.search = None;
                Some(a)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.search = None;
                Some((Vec::new(), Some("The search stopped without an answer.".to_string())))
            }
        }
    }
    fn search_cancel(&mut self) {
        // the thread of the search ends on its own; its answer goes nowhere
        self.search = None;
    }
    fn addon_installed(&mut self) -> bool {
        crate::aacpipe::installed()
    }
    fn url_needs_addon(&mut self, url: &str) -> bool {
        crate::radio_stations::needs_addon(url)
    }
    fn failure_needs_addon(&mut self, why: &str) -> bool {
        crate::audiofmt::needs_addon(why)
    }
    fn holder(&mut self) -> Option<Holder> {
        crate::soundhold::global().conflict_for_new_player("radio", crate::audiosink::mixing()).map(|f| holder_from(&f))
    }
    fn stop_holder(&mut self, holder: &Holder, wait_secs: u64) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (found, reg) = (found_of(holder), crate::soundhold::global());
        let spawned = std::thread::Builder::new().name("iyakki-soundstop".into()).spawn({
            let tx = tx.clone();
            move || {
                let _ = tx.send(reg.stop_here(&found, std::time::Duration::from_secs(wait_secs)));
            }
        });
        if spawned.is_err() {
            let _ = tx.send(Err("the stop could not start".into()));
        }
        self.stop = Some(rx);
    }
    fn stop_answer(&mut self) -> Option<Result<String, String>> {
        let rx = self.stop.as_ref()?;
        match rx.try_recv() {
            Ok(a) => {
                self.stop = None;
                Some(a)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.stop = None;
                Some(Err("the stop did not finish".into()))
            }
        }
    }
    fn languages(&mut self) -> Vec<Lang> {
        crate::radio_stations::LANGUAGES.iter().map(|l| Lang { name: l.name.to_string(), stations: l.stations.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect() }).collect()
    }
    fn audit(&mut self, action: &str, subject: &str) {
        (self.audit)(action, subject);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::radio::MemRadio;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn the_player_state_the_levels_and_the_volume_leave_in_the_wire_the_tile_reads() {
        let mut m = MemRadio::new();
        assert_eq!(j(call_on(&mut m, "state", "{}"))["state"], json!("Idle"));
        assert_eq!(j(call_on(&mut m, "is_active", "{}")), json!({ "yes": false }));
        assert_eq!(j(call_on(&mut m, "volume", "{}")), json!({ "v": 50 }));
        j(call_on(&mut m, "set_volume", r#"{"v":250}"#));
        assert_eq!(m.volume_now(), 100, "a volume past the top is cut");
        m.set_state(RadioState::Playing { station: "Alpha One".into(), title: "A song".into(), kbps: 128 });
        m.set_active(true);
        let s = j(call_on(&mut m, "state", "{}"));
        let back: RadioState = serde_json::from_value(s["state"].clone()).unwrap();
        assert_eq!(back, RadioState::Playing { station: "Alpha One".into(), title: "A song".into(), kbps: 128 });
        assert_eq!(j(call_on(&mut m, "levels", "{}"))["levels"].as_array().unwrap().len(), BANDS);
        assert_eq!(j(call_on(&mut m, "pause", "{}")), json!({ "yes": true }));
        assert_eq!(j(call_on(&mut m, "is_paused", "{}")), json!({ "yes": true }));
        assert_eq!(j(call_on(&mut m, "resume", "{}")), json!({ "yes": true }));
        j(call_on(&mut m, "stop", "{}"));
        assert_eq!(j(call_on(&mut m, "is_active", "{}")), json!({ "yes": false }));
    }

    // F-SDK-233: the audio installer's route is the port's answer; the wire carries it as `route` and `item`. To remove: delete this test with the arm.
    #[test]
    fn the_audio_installer_route_leaves_in_the_wire_as_the_port_names_it() {
        let mut m = MemRadio::new();
        assert_eq!(j(call_on(&mut m, "addon_installer", "{}")), json!({ "route": "quickinstall", "item": "ffmpeg" }), "the media tools of the Store's Setup page");
        m.set_installer("setup", "audio-codecs");
        assert_eq!(j(call_on(&mut m, "addon_installer", "{}")), json!({ "route": "setup", "item": "audio-codecs" }));
    }

    #[test]
    fn a_station_is_played_added_trusted_and_removed_through_the_port_and_a_refusal_is_the_sentence() {
        let mut m = MemRadio::new();
        let st = Station::new("Alpha One", "https://alpha.example.org/one.mp3");
        assert_eq!(j(call_on(&mut m, "play", &json!({ "station": st }).to_string())), json!({}));
        assert!(m.calls().iter().any(|c| c.contains("Alpha One")), "{:?}", m.calls());
        assert!(j(call_on(&mut m, "play", r#"{"station":5}"#))["error"].is_string());
        let added = j(call_on(&mut m, "add", r#"{"name":"Mine","url":"https://mine.example.org/s"}"#));
        assert_eq!(added["station"]["name"], "Mine");
        assert_eq!(j(call_on(&mut m, "mine", "{}"))["stations"][0]["url"], "https://mine.example.org/s");
        assert_eq!(j(call_on(&mut m, "remove", r#"{"name":"Mine"}"#)), json!({}));
        assert!(m.mine_names().is_empty());
        m.set_add_error(Some("That address is not allowed."));
        assert_eq!(j(call_on(&mut m, "add", r#"{"name":"x","url":"y"}"#))["error"], "That address is not allowed.");
        m.deny_host("blocked.example.org");
        assert_eq!(j(call_on(&mut m, "allows_host", r#"{"host":"blocked.example.org"}"#)), json!({ "yes": false }));
        assert_eq!(j(call_on(&mut m, "allows_host", r#"{"host":"alpha.example.org"}"#)), json!({ "yes": true }));
    }

    #[test]
    fn a_search_and_the_stop_of_a_player_in_the_way_are_started_by_one_call_and_answered_by_another() {
        let mut m = MemRadio::new();
        j(call_on(&mut m, "search", r#"{"words":"jazz"}"#));
        assert!(m.search_running());
        assert_eq!(j(call_on(&mut m, "search_answer", "{}")), json!({ "answer": null }), "still running");
        m.answer_search(vec![("Jazz FM", "https://jazz.example.org/s")], Some("one directory was out of reach"));
        let a = j(call_on(&mut m, "search_answer", "{}"));
        assert_eq!((a["answer"]["stations"][0][0].as_str(), a["answer"]["stations"][0][1].as_str(), a["answer"]["note"].as_str()), (Some("Jazz FM"), Some("https://jazz.example.org/s"), Some("one directory was out of reach")));
        assert_eq!(j(call_on(&mut m, "search_answer", "{}")), json!({ "answer": null }), "an answer is given once");
        let h = Holder { says: "TALES is reading".into(), own_key: Some("tales".into()), outside: None };
        m.set_holder(Some(h.clone()));
        let got = j(call_on(&mut m, "holder", "{}"));
        assert_eq!((got["holder"]["says"].as_str(), got["holder"]["own_key"].as_str()), (Some("TALES is reading"), Some("tales")));
        j(call_on(&mut m, "stop_holder", &json!({ "holder": holder_json(&h), "wait_secs": 500 }).to_string()));
        assert_eq!(m.stops(), vec!["TALES is reading".to_string()]);
        let r = j(call_on(&mut m, "stop_answer", "{}"));
        assert_eq!(r["answer"]["ok"], "Stopped.");
        let outside = Holder { says: "mpv is using the sound card".into(), own_key: None, outside: Some((4242, "mpv".into())) };
        assert_eq!(holder_of(&holder_json(&outside)), outside, "an outside program travels whole");
    }

    #[test]
    fn the_languages_and_the_addon_questions_are_answered_and_only_the_radios_own_audit_lines_pass() {
        let mut m = MemRadio::new();
        let l = j(call_on(&mut m, "languages", "{}"));
        assert_eq!((l["languages"][0]["name"].as_str(), l["languages"][0]["stations"][0][0].as_str()), (Some("Alpha"), Some("Alpha One")));
        assert_eq!(j(call_on(&mut m, "addon_installed", "{}")), json!({ "yes": true }));
        m.set_addon(false);
        assert_eq!(j(call_on(&mut m, "addon_installed", "{}")), json!({ "yes": false }));
        assert_eq!(j(call_on(&mut m, "url_needs_addon", r#"{"url":"https://alpha.example.org/two.aac"}"#)), json!({ "yes": true }));
        assert_eq!(j(call_on(&mut m, "audit", r#"{"action":"radio.play","subject":"Alpha One\nforged"}"#)), json!({}));
        let before = m.calls().len();
        assert!(j(call_on(&mut m, "audit", r#"{"action":"login.ok","subject":"root"}"#))["error"].is_string());
        assert_eq!(m.calls().len(), before, "nothing was written for a line that is not the radio's");
        assert!(call_on(&mut m, "nope", "{}").is_err());
        assert!(call_on(&mut m, "state", "nope").is_err());
    }
}
