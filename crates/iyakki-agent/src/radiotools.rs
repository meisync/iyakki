//! The assistant's radio tools: "play a tamil online fm" in the chat finds a station and plays it in the same player
//! the RADIO app uses (so the app shows what plays, and its stop key stops it).
//!
//! Stations come from three places, searched together: the person's own saved stations, the built-in list by language
//! (`radio_stations`), and the community Radio Browser directory on the internet (`Directory`). The directory is only
//! asked through an injectable [`Fetcher`] (so tests never need the network), only on hosts the account may reach,
//! with short timeouts, and results are kept in memory for an hour. Offline, or when the account may not reach the
//! directory, the built-in and saved stations still work. The directory is asked for MP3 streams only (dead stations
//! and HLS playlists are dropped); the built-in list also has AAC and HLS stations, which say "needs the audio add-on"
//! until the person has installed it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_proxy::Upstream;
use iyakki_sec::policy::{App, Policy};
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;
use crate::radio::{self, RadioState, Station, StationStore, LANGUAGES};
use crate::services::Services;

/// How long a directory answer is reused.
pub const CACHE_SECS: u64 = 3600;
/// The community directory: several mirrors, tried in this order.
pub const MIRRORS: &[&str] = &["https://de1.api.radio-browser.info", "https://all.api.radio-browser.info", "https://nl1.api.radio-browser.info", "https://at1.api.radio-browser.info"];
/// How many mirrors are tried before the directory counts as unreachable.
const MAX_MIRROR_TRIES: usize = 3;
/// How long one station gets to start playing.
const START_WAIT: Duration = Duration::from_secs(8);
/// How many stations `radio_play` tries before giving up.
const MAX_TRIES: usize = 4;

// ------------------------------------------------------------------ stations found

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Saved,
    BuiltIn,
    Directory,
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Source::Saved => "saved",
            Source::BuiltIn => "built-in",
            Source::Directory => "directory",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub url: String,
    pub source: Source,
    pub language: String,
    pub kbps: u32,
    pub tags: String,
    pub country: String,
    pub score: f64,
}

impl Found {
    fn facts(&self) -> String {
        let mut v: Vec<String> = Vec::new();
        if !self.language.is_empty() {
            v.push(self.language.clone());
        }
        if crate::radio_stations::needs_addon(&self.url) && !crate::aacpipe::installed() {
            v.push("needs the audio add-on (AAC), which RADIO can install".into());
        }
        if self.kbps > 0 {
            v.push(format!("{} kbps", self.kbps));
        }
        v.join(", ")
    }

    fn line(&self) -> String {
        let mut extra = vec![self.source.label().to_string()];
        if !self.country.is_empty() {
            extra.push(self.country.clone());
        }
        let facts = self.facts();
        format!("[{}] {}{} ({})", self.id, self.name, if facts.is_empty() { String::new() } else { format!(" — {facts}") }, extra.join(", "))
    }
}

fn slug(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    t.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

fn fnv(s: &str) -> u32 {
    s.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// A station name from outside, made safe to show a model: one line, no control characters, not too long.
fn clean_name(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control() || c.is_whitespace()).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(60).collect()
}

/// Whether the player can play this address: not a file type it does not decode (AAC and HLS need the audio add-on, which
/// the station list says).
fn playable_url(u: &str) -> bool {
    if radio::valid_url(u).is_err() {
        return false;
    }
    let path = u.split(['?', '#']).next().unwrap_or(u).to_ascii_lowercase();
    ![".ogg", ".opus", ".mp4", ".flac", ".m4a", ".wma"].iter().any(|e| path.ends_with(e))
}

fn norm(s: &str) -> String {
    s.to_lowercase().replace(['’', '‘'], "'")
}

// ------------------------------------------------------------------ understanding what was asked

/// What a request like "play a tamil online fm" means: a language, genre tags, and the words left for the name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub language: Option<String>,
    pub tags: Vec<String>,
    pub words: Vec<String>,
    pub raw: String,
}

const NOISE: &[&str] = &[
    "play", "a", "an", "the", "some", "me", "please", "online", "live", "fm", "radio", "radios", "station", "stations", "channel", "channels", "internet", "web", "stream", "streaming", "music", "songs", "song", "on", "to", "listen", "put", "start", "find", "for", "i", "want", "can", "you", "tune", "in", "of", "and", "my", "any", "good", "best", "new", "something", "with", "from", "turn", "tamil-fm",
];

const GENRES: &[&str] = &["news", "pop", "rock", "jazz", "classical", "devotional", "melody", "hits", "kuthu", "oldies", "folk", "hiphop", "dance", "sports", "talk", "rap", "electronic", "lofi", "metal", "country", "blues", "reggae", "ambient", "christian", "comedy", "carnatic"];

const LANGUAGE_ALIASES: &[(&str, &str)] = &[
    ("kollywood", "Tamil"),
    ("tamizh", "Tamil"),
    ("தமிழ்", "Tamil"),
    ("தமிழ", "Tamil"),
    ("bollywood", "Hindi"),
    ("हिंदी", "Hindi"),
    ("हिन्दी", "Hindi"),
    ("tollywood", "Telugu"),
    ("తెలుగు", "Telugu"),
    ("mollywood", "Malayalam"),
    ("മലയാളം", "Malayalam"),
    ("sandalwood", "Kannada"),
    ("ಕನ್ನಡ", "Kannada"),
    ("español", "Spanish"),
    ("francais", "French"),
    ("français", "French"),
    ("deutsch", "German"),
];

fn canonical_language(word: &str) -> Option<String> {
    let w = word.to_lowercase();
    if let Some((_, l)) = LANGUAGE_ALIASES.iter().find(|(a, _)| *a == w) {
        return Some((*l).to_string());
    }
    LANGUAGES.iter().find(|l| l.name.to_lowercase() == w).map(|l| l.name.to_string())
}

fn canonical_tag(word: &str) -> Option<String> {
    let w = match word {
        "kutthu" | "koothu" | "kuthu" => "kuthu",
        "hit" => "hits",
        "bhakti" | "bhajan" | "spiritual" | "prayer" => "devotional",
        "oldie" | "retro" | "golden" => "oldies",
        "hip-hop" => "hiphop",
        "sport" => "sports",
        other => other,
    };
    GENRES.contains(&w).then(|| w.to_string())
}

impl Query {
    pub fn parse(raw: &str, language: Option<&str>, tag: Option<&str>) -> Query {
        let mut q = Query { raw: raw.trim().to_string(), ..Query::default() };
        let trim = |c: char| c.is_ascii_punctuation() || matches!(c, '“' | '”' | '‘' | '’' | '«' | '»' | '…' | '।');
        if let Some(l) = language.map(str::trim).filter(|l| !l.is_empty()) {
            q.language = Some(canonical_language(l).unwrap_or_else(|| l.to_string()));
        }
        if let Some(t) = tag.map(str::trim).filter(|t| !t.is_empty()) {
            let t = t.to_lowercase();
            q.tags.push(canonical_tag(&t).unwrap_or(t));
        }
        for w in raw.split_whitespace().map(|w| w.trim_matches(trim)).filter(|w| !w.is_empty()) {
            let lw = w.to_lowercase();
            if let Some(l) = canonical_language(w) {
                // "bollywood" and "kollywood" say a language; the first one named wins
                if q.language.is_none() {
                    q.language = Some(l);
                }
            } else if let Some(t) = canonical_tag(&lw) {
                if !q.tags.contains(&t) {
                    q.tags.push(t);
                }
            } else if !NOISE.contains(&lw.as_str()) && !q.words.contains(&lw) {
                q.words.push(lw);
            }
        }
        q
    }

    fn is_empty(&self) -> bool {
        self.language.is_none() && self.tags.is_empty() && self.words.is_empty()
    }

    fn name_matches(&self, name: &str) -> bool {
        let n = norm(name);
        !self.words.is_empty() && self.words.iter().all(|w| n.contains(&norm(w)))
    }
}

// ------------------------------------------------------------------ the online directory

/// How the directory is asked: one GET returning the body. Tests give a fake.
pub trait Fetcher: Send + Sync {
    fn get(&self, url: &str) -> Result<String, String>;
}

/// The real thing: the system's short-timeout web client.
pub struct UpstreamFetcher(pub Arc<dyn Upstream>);

impl Fetcher for UpstreamFetcher {
    fn get(&self, url: &str) -> Result<String, String> {
        let r = self.0.request("GET", url, &[("User-Agent".into(), "Iyakki/0.1".into()), ("Accept".into(), "application/json".into())], b"")?;
        if !(200..300).contains(&r.status) {
            return Err(format!("HTTP {}", r.status));
        }
        let body: Vec<u8> = r.body.into_iter().take(2 * 1024 * 1024).collect();
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirError {
    /// The account may not reach any directory host.
    Refused,
    /// No mirror answered.
    Offline(String),
}

fn percent_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn search_path(language: Option<&str>, tag: Option<&str>, name: Option<&str>) -> String {
    let mut p = String::from("/json/stations/search?");
    if let Some(l) = language {
        p.push_str(&format!("language={}&", percent_encode(&l.to_lowercase())));
    }
    if let Some(t) = tag {
        p.push_str(&format!("tag={}&", percent_encode(t)));
    }
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        p.push_str(&format!("name={}&", percent_encode(n)));
    }
    p.push_str("codec=MP3&hidebroken=true&order=clickcount&reverse=true&limit=40");
    p
}

/// The directory's stations out of its JSON answer: working MP3 streams only, best first.
pub fn parse_stations(json_text: &str) -> Result<Vec<Found>, String> {
    let v: Value = serde_json::from_str(json_text).map_err(|e| format!("the directory sent something unreadable: {e}"))?;
    let arr = v.as_array().ok_or("the directory sent something unexpected")?;
    let num = |s: &Value, k: &str| s.get(k).and_then(|x| x.as_u64().or_else(|| x.as_f64().map(|f| f.max(0.0) as u64))).unwrap_or(0);
    let text = |s: &Value, k: &str| s.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let mut out: Vec<Found> = Vec::new();
    for s in arr {
        let ok = s.get("lastcheckok").is_some_and(|x| x.as_i64() == Some(1) || x.as_bool() == Some(true));
        let codec = text(s, "codec").to_lowercase();
        if !ok || !codec.contains("mp3") || s.get("hls").and_then(Value::as_i64) == Some(1) {
            continue;
        }
        let url = Some(text(s, "url_resolved")).filter(|u| !u.is_empty()).unwrap_or_else(|| text(s, "url"));
        let name = clean_name(&text(s, "name"));
        if name.is_empty() || !playable_url(&url) || out.iter().any(|f| f.url == url || norm(&f.name) == norm(&name)) {
            continue;
        }
        let kbps = num(s, "bitrate") as u32;
        let (clicks, votes) = (num(s, "clickcount") as f64, num(s, "votes") as f64);
        let bonus = if (64..=320).contains(&kbps) { kbps.min(192) as f64 / 96.0 } else { 0.0 };
        let language = text(s, "language");
        let language = language.split(',').next().unwrap_or("").trim().to_string();
        let language: String = language.chars().take(1).flat_map(char::to_uppercase).chain(language.chars().skip(1)).collect();
        out.push(Found {
            id: format!("o-{:08x}", fnv(&url)),
            name,
            url,
            source: Source::Directory,
            language,
            kbps,
            tags: text(s, "tags").chars().take(80).collect(),
            country: text(s, "countrycode"),
            score: (1.0 + clicks).ln() + (1.0 + votes).ln() + bonus,
        });
    }
    out.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    Ok(out)
}

/// The online directory with an hour of memory. One per system (in `Services`), shared by every account; whether an
/// account may use it is decided per call.
pub struct Directory {
    fetcher: Mutex<Arc<dyn Fetcher>>,
    cache: Mutex<HashMap<String, (Instant, Vec<Found>)>>,
    now: Mutex<Option<Found>>,
}

impl Directory {
    pub fn new(fetcher: Arc<dyn Fetcher>) -> Directory {
        Directory { fetcher: Mutex::new(fetcher), cache: Mutex::new(HashMap::new()), now: Mutex::new(None) }
    }

    pub fn set_fetcher(&self, f: Arc<dyn Fetcher>) {
        *self.fetcher.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = f;
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }

    fn fetch(&self, path: &str, allowed: &dyn Fn(&str) -> bool) -> Result<Vec<Found>, DirError> {
        if let Some((at, v)) = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(path) {
            if at.elapsed() < Duration::from_secs(CACHE_SECS) {
                return Ok(v.clone());
            }
        }
        let mirrors: Vec<&str> = MIRRORS.iter().copied().filter(|m| allowed(radio::host_of(m).as_str())).collect();
        if mirrors.is_empty() {
            return Err(DirError::Refused);
        }
        let fetcher = self.fetcher.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let mut last = String::from("no answer");
        for m in mirrors.into_iter().take(MAX_MIRROR_TRIES) {
            match fetcher.get(&format!("{m}{path}")).and_then(|body| parse_stations(&body)) {
                Ok(v) => {
                    self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(path.to_string(), (Instant::now(), v.clone()));
                    return Ok(v);
                }
                Err(e) => last = e,
            }
        }
        Err(DirError::Offline(last))
    }

    /// Stations matching the request, best first.
    pub fn search(&self, q: &Query, allowed: &dyn Fn(&str) -> bool) -> Result<Vec<Found>, DirError> {
        let lang = q.language.as_deref();
        let words = q.words.join(" ");
        let name = Some(words.as_str()).filter(|w| !w.is_empty());
        let mut paths: Vec<String> = Vec::new();
        if let Some(t) = q.tags.first() {
            paths.push(search_path(lang, Some(t), name));
            // a station called "Kuthu FM" carries no such tag: look by name too
            let both = if words.is_empty() { t.clone() } else { format!("{words} {t}") };
            paths.push(search_path(lang, None, Some(&both)));
        } else if lang.is_some() || name.is_some() {
            paths.push(search_path(lang, None, name));
        }
        if paths.is_empty() {
            return Ok(vec![]);
        }
        let mut merged: Vec<Found> = Vec::new();
        let mut err: Option<DirError> = None;
        let mut any_ok = false;
        for p in &paths {
            match self.fetch(p, allowed) {
                Ok(v) => {
                    any_ok = true;
                    for f in v {
                        if !merged.iter().any(|m| m.url == f.url) {
                            merged.push(f);
                        }
                    }
                }
                Err(e) => err = Some(e),
            }
        }
        if !any_ok {
            return Err(err.unwrap_or(DirError::Offline("no answer".into())));
        }
        if merged.is_empty() && lang.is_some() && name.is_some() {
            // the words were too narrow: the language alone
            merged = self.fetch(&search_path(lang, None, None), allowed).unwrap_or_default();
        }
        merged.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        Ok(merged)
    }

    fn by_id(&self, id: &str) -> Option<Found> {
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values().flat_map(|(_, v)| v.iter()).find(|f| f.id == id).cloned()
    }

    fn by_name(&self, name: &str) -> Option<Found> {
        let n = norm(name);
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values().flat_map(|(_, v)| v.iter()).find(|f| norm(&f.name) == n).cloned()
    }

    /// The station the assistant started last.
    pub fn now_playing(&self) -> Option<Found> {
        self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

// ------------------------------------------------------------------ the built-in and saved lists

fn builtin_all() -> Vec<Found> {
    let mut v = Vec::new();
    for l in LANGUAGES {
        for (i, (name, url)) in l.stations.iter().enumerate() {
            if playable_url(url) {
                v.push(Found { id: format!("b-{}-{}", slug(l.name), i + 1), name: clean_name(name), url: url.to_string(), source: Source::BuiltIn, language: l.name.to_string(), kbps: 0, tags: String::new(), country: String::new(), score: 0.0 });
            }
        }
    }
    v
}

fn saved_all(store: &StationStore) -> Vec<Found> {
    store.list().into_iter().map(|s| Found { id: format!("s-{}", slug(&s.name)), name: clean_name(&s.name), url: s.url, source: Source::Saved, language: String::new(), kbps: 0, tags: String::new(), country: String::new(), score: 0.0 }).collect()
}

fn builtin_matches(q: &Query) -> Vec<Found> {
    let all = builtin_all();
    if q.is_empty() {
        let first = LANGUAGES.first().map_or("", |l| l.name);
        return all.into_iter().filter(|f| f.language == first).collect();
    }
    let in_lang: Vec<Found> = match &q.language {
        Some(l) => all.iter().filter(|f| f.language.eq_ignore_ascii_case(l)).cloned().collect(),
        None => all,
    };
    let by_words = |f: &&Found| q.words.is_empty() || q.name_matches(&f.name);
    let by_tags = |f: &&Found| q.tags.iter().all(|t| norm(&f.name).contains(t.as_str()));
    let strict: Vec<Found> = in_lang.iter().filter(by_words).filter(by_tags).cloned().collect();
    if !strict.is_empty() {
        return strict;
    }
    // a language with a genre the list does not know still gives that language's stations
    if q.language.is_some() { in_lang.iter().filter(by_words).cloned().collect() } else { vec![] }
}

fn saved_matches(store: &StationStore, q: &Query) -> Vec<Found> {
    let all = saved_all(store);
    if q.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|f| {
            let n = norm(&f.name);
            q.name_matches(&f.name) || q.language.as_ref().is_some_and(|l| n.contains(&l.to_lowercase())) || (q.words.is_empty() && q.tags.iter().any(|t| n.contains(t.as_str())))
        })
        .collect()
}

/// Everything that matches, the person's own first, then the built-in list, then the directory. The second value says
/// why the directory is missing, when it is.
fn search_all(svc: &Services, p: &Policy, user: &str, q: &Query) -> (Vec<Found>, Option<String>) {
    let store = StationStore::new(svc.dir(), user);
    let mut out: Vec<Found> = Vec::new();
    let push = |v: Vec<Found>, out: &mut Vec<Found>| {
        for f in v {
            if !out.iter().any(|o| o.url == f.url || (norm(&o.name) == norm(&f.name) && o.source == f.source)) {
                out.push(f);
            }
        }
    };
    push(saved_matches(&store, q), &mut out);
    push(builtin_matches(q), &mut out);
    let mut note = None;
    if !q.is_empty() {
        match svc.radio_dir.search(q, &|h| p.allows_host(h)) {
            Ok(v) => push(v, &mut out),
            Err(DirError::Refused) => note = Some("Your account may not reach the online radio directory, so only built-in and saved stations are listed.".to_string()),
            Err(DirError::Offline(_)) => note = Some("No internet: the online radio directory could not be reached, so only built-in and saved stations are listed.".to_string()),
        }
    }
    // a name that is exactly a station's name is the one meant
    let exact = norm(q.raw.trim());
    if let Some(i) = out.iter().position(|f| norm(&f.name) == exact) {
        let f = out.remove(i);
        out.insert(0, f);
    }
    (out, note)
}

/// The RADIO app's search box: the same search the assistant's `radio_search` runs (the person's own stations, the built-in lists, then the
/// online directory under the account's host policy), as a list of (name, address) with the reason the directory is missing, when it is.
/// An empty search gives no stations: the box is for looking something up.
pub fn search_stations(svc: &Services, p: &Policy, user: &str, raw: &str, limit: usize) -> (Vec<(String, String)>, Option<String>) {
    let raw = raw.trim();
    if raw.is_empty() {
        return (Vec::new(), None);
    }
    let (found, note) = search_all(svc, p, user, &Query::parse(raw, None, None));
    (found.into_iter().take(limit.clamp(1, 100)).map(|f| (f.name, f.url)).collect(), note)
}

fn find_by_id(svc: &Services, user: &str, id: &str) -> Option<Found> {
    saved_all(&StationStore::new(svc.dir(), user)).into_iter().chain(builtin_all()).find(|f| f.id == id).or_else(|| svc.radio_dir.by_id(id))
}

fn find_by_name(svc: &Services, user: &str, name: &str) -> Option<Found> {
    let n = norm(name.trim());
    saved_all(&StationStore::new(svc.dir(), user)).into_iter().chain(builtin_all()).find(|f| norm(&f.name) == n).or_else(|| svc.radio_dir.by_name(name))
}

// ------------------------------------------------------------------ the tools

pub fn offered(p: &Policy) -> bool {
    p.apps.contains(&App::Radio)
}

pub fn is_radio_tool(name: &str) -> bool {
    matches!(name, "radio_search" | "radio_play" | "radio_stop" | "radio_pause" | "radio_resume" | "radio_volume" | "radio_save" | "radio_add" | "radio_status" | "radio_trust_certificate" | "radio_remove" | "radio_forget_certificate")
}

/// The tool definitions for an account (none without the RADIO app).
pub fn defs(p: &Policy) -> Vec<ToolDef> {
    if !offered(p) {
        return vec![];
    }
    let obj = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let tool = |name: &str, desc: &str, schema: Value, untrusted: bool| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk: Risk::Safe, untrusted };
    let mut trust = tool(
        "radio_trust_certificate",
        "Ask the person to trust the server certificate of a station that failed because its server does not send its full certificate chain (radio_status then names the station, the host and the certificate's SHA-256 fingerprint). Give `station` (its name), `host` and `fingerprint` exactly as radio_status shows them. The person is always asked, with the host and fingerprint on the card; nothing is stored unless they approve. If approved, the station plays again and the exact certificate is remembered for that station only (it asks again when the certificate is renewed). Never call it without the person having asked for this station to be played anyway.",
        obj(json!({"station": {"type": "string"}, "host": {"type": "string"}, "fingerprint": {"type": "string"}}), &["station", "host", "fingerprint"]),
        false,
    );
    trust.risk = Risk::Ask;
    let mut remove = tool("radio_remove", "Remove a station from My stations (the person's own list). `name` is the station's name as the RADIO app or radio_status shows it. The person is always asked first, with the station's name on the card.", obj(json!({"name": {"type": "string"}}), &["name"]), false);
    remove.risk = Risk::Ask;
    let mut forget = tool("radio_forget_certificate", "Forget the server certificate the person trusted for a station in My stations: the station asks again the next time its certificate fails. `name` is the station's name. The person is always asked first.", obj(json!({"name": {"type": "string"}}), &["name"]), false);
    forget.risk = Risk::Ask;
    vec![
        trust,
        remove,
        forget,
        tool(
            "radio_search",
            "Search internet radio stations: the person's saved stations, IYAKKI's built-in list by language, and the online Radio Browser directory (when there is internet). `query` is free text such as \"tamil\", \"tamil fm\", \"kuthu\", \"news\", \"bbc\" or \"jazz\"; words like fm, radio, online and live are ignored. Optional `language` (Tamil, Hindi, ...), `tag` (a genre such as news or devotional) and `limit` (default 8, at most 40). Returns numbered stations with an id for radio_play. Read-only; the online directory lists only MP3 stations that were working at the last check; a few built-in AAC/HLS stations are marked when they need the audio add-on (installed from the RADIO app).",
            obj(json!({"query": {"type": "string"}, "language": {"type": "string"}, "tag": {"type": "string"}, "limit": {"type": "integer"}}), &[]),
            true,
        ),
        tool(
            "radio_play",
            "Play a radio station in IYAKKI's own player (the same one as the RADIO app, which shows it). Give the `id` from radio_search, or a station `name`, or just a `query` like \"tamil online fm\" or \"news radio\" to play the best working match (stations that fail to start are skipped). If several stations match, just play the top one and tell the person which. Replaces anything already playing.",
            obj(json!({"id": {"type": "string"}, "name": {"type": "string"}, "query": {"type": "string"}, "language": {"type": "string"}}), &[]),
            true,
        ),
        tool("radio_stop", "Stop the radio.", obj(json!({}), &[]), false),
        tool("radio_pause", "Pause the radio; radio_resume carries on (live stations continue live).", obj(json!({}), &[]), false),
        tool("radio_resume", "Carry on with a paused radio.", obj(json!({}), &[]), false),
        tool("radio_volume", "Set the radio volume: `level` 0 to 100, or `change` (for example 10 or -10) from where it is now.", obj(json!({"level": {"type": "integer"}, "change": {"type": "integer"}}), &[]), false),
        tool("radio_status", "What the radio is playing now (station, song title when the station sends one, volume).", obj(json!({}), &[]), true),
        tool("radio_add", "Add a station the person names or that you found (for example on a radio website) to My stations. `name` is a short name (up to 40 characters) and `url` the direct http(s) stream address of an MP3 or AAC stream. Only hosts the account may reach are accepted. Tell the person which station you added; radio_play can then play it by name.", obj(json!({"name": {"type": "string"}, "url": {"type": "string"}}), &["name", "url"]), false),
        tool("radio_save", "Keep a station in the person's own list (My stations in the RADIO app). `name` is a station name or id from radio_search; leave it out to keep the station that is playing now.", obj(json!({"name": {"type": "string"}}), &[]), false),
    ]
}

/// The one-line meaning of a call, for the tool log and approval prompts.
pub fn describe(name: &str, args: &Value) -> Option<String> {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
    match name {
        "radio_play" => Some(format!("play the radio: {}", s("id").or_else(|| s("name")).or_else(|| s("query")).unwrap_or("the best match"))),
        "radio_search" => Some(format!("search radio stations for “{}”", s("query").or_else(|| s("language")).or_else(|| s("tag")).unwrap_or("everything"))),
        "radio_trust_certificate" => Some(format!("TRUST the certificate of {} for the station {} (SHA-256 fingerprint {}); only do this if you know the station, because someone on your network could pretend to be it", s("host").unwrap_or("(no host)"), s("station").unwrap_or("(no name)"), s("fingerprint").map(iyakki_proxy::certinfo::fingerprint_groups).unwrap_or_default())),
        "radio_add" => Some(format!("add the station {} to My stations", s("name").unwrap_or("(no name)"))),
        "radio_save" => Some(format!("keep {} in My stations", s("name").unwrap_or("the playing station"))),
        "radio_remove" => Some(format!("REMOVE the station {} from My stations", s("name").unwrap_or("(no name)"))),
        "radio_forget_certificate" => Some(format!("forget the trusted certificate of the station {}", s("name").unwrap_or("(no name)"))),
        _ => None,
    }
}

pub fn call(name: &str, args: &Value, svc: &Services, p: &Policy, user: &str) -> Result<String, String> {
    if !offered(p) {
        return Err("your account may not use the radio".into());
    }
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
    let radio = &svc.radio;
    match name {
        "radio_search" => {
            let q = Query::parse(s("query").unwrap_or(""), s("language"), s("tag"));
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8).clamp(1, 40) as usize;
            let (found, note) = search_all(svc, p, user, &q);
            if found.is_empty() {
                let mut m = format!("No radio station matches “{}”.", q.raw);
                if let Some(n) = note {
                    m.push(' ');
                    m.push_str(&n);
                }
                return Ok(m);
            }
            let total = found.len();
            let mut out = format!("{} station{} for “{}”{}:\n", total.min(limit), if total.min(limit) == 1 { "" } else { "s" }, q.raw, if q.language.is_some() { format!(" ({})", q.language.as_deref().unwrap_or("")) } else { String::new() });
            for (i, f) in found.iter().take(limit).enumerate() {
                out.push_str(&format!("{}. {}\n", i + 1, f.line()));
            }
            if let Some(n) = note {
                out.push_str(&format!("{n}\n"));
            }
            out.push_str("Play one with radio_play (its id). If the person did not choose, play the first and say which one it is.");
            Ok(out)
        }
        "radio_play" => {
            let (cands, note, wanted) = if let Some(id) = s("id") {
                let f = find_by_id(svc, user, id).ok_or_else(|| format!("no station with the id {id}; run radio_search first"))?;
                (vec![f], None, id.to_string())
            } else if let Some(q) = s("name").or_else(|| s("query")) {
                let query = Query::parse(q, s("language"), None);
                let (found, note) = search_all(svc, p, user, &query);
                (found, note, q.to_string())
            } else if let Some(l) = s("language") {
                let (found, note) = search_all(svc, p, user, &Query::parse("", Some(l), None));
                (found, note, l.to_string())
            } else {
                let (found, note) = search_all(svc, p, user, &Query::default());
                (found, note, "radio".to_string())
            };
            if cands.is_empty() {
                return Err(format!("No radio station matches “{wanted}”.{}", note.map_or(String::new(), |n| format!(" {n}"))));
            }
            let mut refused: Vec<String> = Vec::new();
            let mut failed: Vec<String> = Vec::new();
            let mut tried = 0;
            for (i, c) in cands.iter().enumerate() {
                let host = radio::host_of(&c.url);
                if !p.allows_host(&host) {
                    if !refused.contains(&host) {
                        refused.push(host);
                    }
                    continue;
                }
                if tried >= MAX_TRIES {
                    break;
                }
                tried += 1;
                match start_and_wait(svc, p, user, c, &cands) {
                    Ok(kbps) => {
                        *svc.radio_dir.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(c.clone());
                        let mut shown = c.clone();
                        if shown.kbps == 0 {
                            shown.kbps = kbps;
                        }
                        let mut m = format!("Playing {}", c.name);
                        let facts = shown.facts();
                        if !facts.is_empty() {
                            m.push_str(&format!(" ({facts})"));
                        }
                        m.push_str(&format!(" from the {} list. The RADIO app shows it; radio_stop stops it.", c.source.label()));
                        let others: Vec<&str> = cands.iter().skip(i + 1).filter(|o| !refused.contains(&radio::host_of(&o.url))).take(3).map(|o| o.name.as_str()).collect();
                        if !others.is_empty() {
                            m.push_str(&format!(" Other matches: {}.", others.join(", ")));
                        }
                        if !failed.is_empty() {
                            m.push_str(&format!(" Skipped (would not start): {}.", failed.join("; ")));
                        }
                        if let Some(n) = note {
                            m.push_str(&format!(" {n}"));
                        }
                        return Ok(m);
                    }
                    Err(why) => failed.push(format!("{}: {why}", c.name)),
                }
            }
            if failed.is_empty() && !refused.is_empty() {
                return Err(format!("your account may not reach {}", refused.join(", ")));
            }
            Err(format!("Could not start a station for “{wanted}”: {}.{}", failed.join("; "), if refused.is_empty() { String::new() } else { format!(" Not allowed to reach: {}.", refused.join(", ")) }))
        }
        "radio_stop" => {
            let was = radio.is_active();
            radio.stop();
            Ok(if was { "Stopped the radio.".into() } else { "The radio was not playing.".into() })
        }
        "radio_pause" => {
            if radio.pause() {
                Ok("Paused the radio. Say \"resume\" to carry on.".into())
            } else if radio.is_paused() {
                Ok("The radio is already paused.".into())
            } else {
                Err("The radio is not playing.".into())
            }
        }
        "radio_resume" => {
            if radio.resume() { Ok("The radio plays again.".into()) } else { Err("The radio is not paused.".into()) }
        }
        "radio_volume" => {
            let now = radio.volume() as i64;
            let level = match (args.get("level").and_then(Value::as_i64), args.get("change").and_then(Value::as_i64)) {
                (Some(l), _) => l,
                (None, Some(c)) => now + c,
                _ => return Err("give a `level` from 0 to 100, or a `change` such as 10 or -10".into()),
            };
            radio.set_volume(level.clamp(0, 100) as u8);
            Ok(format!("Radio volume is {}%.", radio.volume()))
        }
        "radio_status" => Ok(match radio.state() {
            RadioState::Idle => "The radio is not playing.".into(),
            RadioState::Connecting(n) => format!("Connecting to {}.{}", clean_name(&n), radio.notice().map_or(String::new(), |t| format!(" ({}.)", clean_name(&t)))),
            RadioState::Playing { station, title, kbps } => format!(
                "{} {}{}{}. Volume {}%.{}",
                if radio.is_paused() { "Paused:" } else { "Playing" },
                clean_name(&station),
                if kbps > 0 { format!(" ({kbps} kbps)") } else { String::new() },
                if title.is_empty() { String::new() } else { format!(", now: {}", clean_name(&title)) },
                radio.volume(),
                radio.notice().map_or(String::new(), |t| format!(" ({}.)", clean_name(&t)))
            ),
            RadioState::Failed { station, why } => {
                let waiting = radio.cert_problem().filter(|c| c.station == station && c.trustable).map(|c| format!(" [A certificate decision is waiting for the person: station {}, host {}, SHA-256 {}. Only if they ask to play it anyway, use radio_trust_certificate; they are asked first.]", clean_name(&c.station), c.host, iyakki_proxy::certinfo::fingerprint_groups(&c.sha256))).unwrap_or_default();
                format!("{} would not play: {why}{waiting}", clean_name(&station))
            }
        }),
        "radio_add" => {
            let n = radio::valid_name(args.get("name").and_then(Value::as_str).unwrap_or(""))?;
            let u = radio::valid_url(args.get("url").and_then(Value::as_str).unwrap_or(""))?;
            let host = radio::host_of(&u);
            if !p.allows_host(&host) {
                return Err(format!("your account may not reach {host}"));
            }
            let st = StationStore::new(svc.dir(), user).add(&n, &u)?;
            svc.toollog.record(svc.tool_log_days(), user, "radio.add", &host, true, "");
            Ok(format!("Added {} to My stations (RADIO app).", st.name))
        }
        "radio_trust_certificate" => {
            // the approval card named the host and the fingerprint; what is stored must be exactly that, and only for the
            // certificate the radio itself just saw
            let (station, host, fp) = (s("station").ok_or("say which station")?, s("host").ok_or("say the host")?, s("fingerprint").ok_or("say the fingerprint")?);
            let problem = radio.cert_problem().ok_or("no station is waiting for a certificate decision; play the station first")?;
            if !problem.station.eq_ignore_ascii_case(station) || !problem.host.eq_ignore_ascii_case(host) || iyakki_proxy::certinfo::norm_fingerprint(&problem.sha256) != iyakki_proxy::certinfo::norm_fingerprint(fp) {
                return Err(format!("that is not the certificate waiting for a decision (it is {} for {}, SHA-256 {})", problem.host, problem.station, iyakki_proxy::certinfo::fingerprint_groups(&problem.sha256)));
            }
            if !p.allows_host(&problem.host) {
                return Err(format!("your account may not reach {}", problem.host));
            }
            let found = find_by_name(svc, user, &problem.station).ok_or("I do not know that station")?;
            let store = StationStore::new(svc.dir(), user);
            store.trust(&Station::new(&found.name, &found.url), &problem)?;
            svc.toollog.record(svc.tool_log_days(), user, "radio.trust", &problem.host, true, &format!("sha256 {}", iyakki_proxy::certinfo::short_fingerprint(&problem.sha256)));
            let again = find_by_name(svc, user, &problem.station).ok_or("the station was not kept")?;
            match start_and_wait(svc, p, user, &again, &[]) {
                Ok(_) => Ok(format!("Trusted the certificate of {} for {} and it plays now. It is remembered for this station only; when the certificate is renewed the person is asked again.", problem.host, problem.station)),
                Err(why) => Err(format!("Trusted the certificate but the station still would not start: {why}")),
            }
        }
        "radio_save" => {
            let target = match s("name") {
                Some(n) => find_by_id(svc, user, n).or_else(|| find_by_name(svc, user, n)).ok_or_else(|| format!("I do not know a station called “{n}”; run radio_search first"))?,
                None => match svc.radio_dir.now_playing() {
                    Some(f) => f,
                    None => match radio.state() {
                        RadioState::Playing { station, .. } | RadioState::Connecting(station) => find_by_name(svc, user, &station).ok_or("say which station to keep (a name or id from radio_search)")?,
                        _ => return Err("nothing is playing; say which station to keep (a name or id from radio_search)".into()),
                    },
                },
            };
            if target.source == Source::Saved {
                return Ok(format!("{} is already in My stations.", target.name));
            }
            let name: String = target.name.chars().take(40).collect();
            let st = StationStore::new(svc.dir(), user).add(&name, &target.url)?;
            svc.toollog.record(svc.tool_log_days(), user, "radio.add", &radio::host_of(&st.url), true, "");
            Ok(format!("Kept {} in My stations (RADIO app).", st.name))
        }
        "radio_remove" => {
            let n = s("name").ok_or("say which station to remove")?;
            let store = StationStore::new(svc.dir(), user);
            let st = store.list().into_iter().find(|x| x.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("there is no station called “{n}” in My stations"))?;
            store.remove(&st.name)?;
            svc.toollog.record(svc.tool_log_days(), user, "radio.remove", &radio::host_of(&st.url), true, "");
            Ok(format!("Removed {} from My stations.", st.name))
        }
        "radio_forget_certificate" => {
            let n = s("name").ok_or("say which station")?;
            let store = StationStore::new(svc.dir(), user);
            let st = store.list().into_iter().find(|x| x.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("there is no station called “{n}” in My stations"))?;
            let pin = st.cert_pin.clone().ok_or_else(|| format!("no certificate is trusted for {}", st.name))?;
            store.forget_trust(&st.name)?;
            svc.toollog.record(svc.tool_log_days(), user, "radio.trust.revoked", &pin.host, true, &format!("sha256 {}", iyakki_proxy::certinfo::short_fingerprint(&pin.sha256)));
            Ok(format!("{} no longer trusts the certificate of {}; it is asked about again if the station fails on it.", st.name, pin.host))
        }
        _ => Err(format!("unknown radio tool {name}")),
    }
}

/// Starts one station and waits until it plays or fails. The audit entry names the host only.
fn start_and_wait(svc: &Services, p: &Policy, user: &str, c: &Found, around: &[Found]) -> Result<u32, String> {
    svc.toollog.record(svc.tool_log_days(), user, "radio.play", &radio::host_of(&c.url), true, "");
    let pol = p.clone();
    let allow: Arc<dyn Fn(&str) -> bool + Send + Sync> = Arc::new(move |h| pol.allows_host(h));
    // a saved station carries the certificate its owner approved, when there is one
    let pin = StationStore::new(svc.dir(), user).list().into_iter().find(|s| s.name == c.name && s.url == c.url).and_then(|s| s.cert_pin);
    // the stations the radio may move on to when this one drops: My stations when it is one of them, else what the search found
    let mine = StationStore::new(svc.dir(), user).list();
    let list: Vec<Station> = if mine.iter().any(|s| s.url == c.url) { mine } else { around.iter().filter(|f| p.allows_host(&radio::host_of(&f.url))).map(|f| Station::new(&f.name, &f.url)).collect() };
    let (me, who) = (svc.me.clone(), user.to_string());
    let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |action, subject| {
        if let Some(sv) = me.upgrade() {
            sv.toollog.record(sv.tool_log_days(), &who, action, subject, true, "");
        }
    });
    svc.radio.play_in(&Station { cert_pin: pin, ..Station::new(&c.name, &c.url) }, allow, &svc.voice_settings().play_cmd, iyakki_tile_api::radio::Around { list, audit: Some(audit) });
    let t0 = Instant::now();
    loop {
        match svc.radio.state() {
            RadioState::Playing { kbps, .. } => return Ok(kbps),
            RadioState::Failed { why, .. } => return Err(why),
            _ => {}
        }
        if t0.elapsed() > START_WAIT {
            svc.radio.stop();
            return Err(format!("did not start within {} seconds", START_WAIT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{start, RunEvent, RunLimits, Tools, UserTools, AGENT_SYSTEM_PROMPT};
    use crate::chat::{ChatBackend, Message, ModelTurn, ToolCall};
    use iyakki_proxy::{StreamHead, Streamer, UpstreamResponse};
    use iyakki_sec::policy::Role;
    use std::collections::VecDeque;

    struct Dead;
    impl Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
            Err("no internet".into())
        }
    }

    /// The directory: the fixture for any search, or "offline".
    struct FakeDir {
        body: Mutex<Option<String>>,
        asked: Mutex<Vec<String>>,
    }
    impl FakeDir {
        fn new(body: Option<&str>) -> Arc<FakeDir> {
            Arc::new(FakeDir { body: Mutex::new(body.map(str::to_string)), asked: Mutex::new(vec![]) })
        }
    }
    impl Fetcher for FakeDir {
        fn get(&self, url: &str) -> Result<String, String> {
            self.asked.lock().unwrap().push(url.to_string());
            self.body.lock().unwrap().clone().ok_or_else(|| "no internet".into())
        }
    }

    /// Streams: silent MP3 for every address except ones containing "dead".
    struct Streams;
    impl Streamer for Streams {
        fn open(&self, url: &str, _: &[(String, String)]) -> Result<StreamHead, String> {
            if url.contains("dead") {
                return Err("connection refused".into());
            }
            // a live station does not end: frames keep coming, paced, for at most ~10 s (a test that forgets `stop` leaks no thread for long).
            // A short fixed body ended in a few ms and the state went back to Idle before a loaded test machine looked at it (gate 2026-12-20).
            struct Live(u32);
            impl std::io::Read for Live {
                fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                    if self.0 >= 1000 {
                        return Ok(0);
                    }
                    self.0 += 1;
                    std::thread::park_timeout(Duration::from_millis(10));
                    let n = out.len().min(417);
                    out[..n].fill(0);
                    if n >= 4 {
                        out[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
                    }
                    Ok(n)
                }
            }
            Ok(StreamHead { status: 200, headers: vec![("content-type".into(), "audio/mpeg".into()), ("icy-br".into(), "128".into())], body: Box::new(Live(0)) })
        }
    }

    const FIXTURE: &str = r#"[
      {"name":"Low Tamil","url_resolved":"https://low.example.org/stream","codec":"MP3","bitrate":64,"language":"tamil","tags":"tamil,hits","countrycode":"IN","votes":5,"clickcount":100,"lastcheckok":1},
      {"name":"Dead Tamil","url_resolved":"https://dead.example.org/stream","codec":"MP3","bitrate":128,"language":"tamil","tags":"","countrycode":"IN","votes":9000,"clickcount":90000,"lastcheckok":0},
      {"name":"Hls Tamil","url_resolved":"https://hls.example.org/live.m3u8","codec":"AAC","bitrate":128,"language":"tamil","votes":9000,"clickcount":90000,"lastcheckok":1,"hls":1},
      {"name":"Aac Tamil","url_resolved":"https://aac.example.org/live","codec":"AAC+","bitrate":64,"language":"tamil","votes":9000,"clickcount":90000,"lastcheckok":1},
      {"name":"Big Tamil FM","url_resolved":"https://big.example.org/live.mp3","codec":"MP3","bitrate":128,"language":"tamil","tags":"tamil,kuthu","countrycode":"IN","votes":300,"clickcount":5000,"lastcheckok":1},
      {"name":"Down Tamil","url_resolved":"https://dead2.example.org/stream","codec":"MP3","bitrate":128,"language":"tamil","votes":200,"clickcount":4000,"lastcheckok":1}
    ]"#;

    struct W {
        svc: Arc<Services>,
        tools: UserTools,
        dir: Arc<FakeDir>,
    }

    fn world(tag: &str, hosts: &[&str], body: Option<&str>) -> W {
        let d = std::env::temp_dir().join(format!("iyakki-radiotools-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        svc.radio.set_streamer(Arc::new(Streams));
        svc.radio.set_retry_wait(Duration::from_millis(20));
        svc.settings.lock().unwrap().update(|s| s.voice.play_cmd = "cat".into()).unwrap();
        let dir = FakeDir::new(body);
        svc.radio_dir.set_fetcher(dir.clone());
        let mut policy = Role::User.template();
        policy.net_hosts = hosts.iter().map(|h| h.to_string()).collect();
        let tools = UserTools::new("alice", policy, svc.clone(), Arc::new(crate::cli::tests::MockHost::default()), vec![]);
        W { svc, tools, dir }
    }

    fn lines_with(text: &str, what: &str) -> Vec<String> {
        text.lines().filter(|l| l.contains(what)).map(str::to_string).collect()
    }

    struct Script(Mutex<VecDeque<ModelTurn>>);
    impl ChatBackend for Script {
        fn complete(&self, _: &[Message]) -> Result<String, String> {
            Err("unused".into())
        }
        fn complete_tools(&self, _: &[Message], _: &[ToolSpec]) -> Result<ModelTurn, String> {
            self.0.lock().unwrap().pop_front().ok_or_else(|| "script exhausted".to_string())
        }
    }

    #[test]
    fn requests_are_understood() {
        let q = Query::parse("play a tamil online fm", None, None);
        assert_eq!((q.language.as_deref(), q.tags.is_empty(), q.words.is_empty()), (Some("Tamil"), true, true), "{q:?}");
        let q = Query::parse("play some kuthu songs", None, None);
        assert_eq!((q.language, q.tags, q.words), (None, vec!["kuthu".to_string()], vec![]));
        assert_eq!(Query::parse("தமிழ் ரேடியோ", None, None).language.as_deref(), Some("Tamil"));
        assert_eq!(Query::parse("kollywood", None, None).language.as_deref(), Some("Tamil"));
        let q = Query::parse("BBC news radio", None, None);
        assert_eq!((q.tags, q.words), (vec!["news".to_string()], vec!["bbc".to_string()]));
        let q = Query::parse("hits", Some("tamil"), None);
        assert_eq!((q.language.as_deref(), q.tags), (Some("Tamil"), vec!["hits".to_string()]));
        assert!(Query::parse("play the radio", None, None).is_empty());
        assert!(search_path(Some("Tamil"), None, None).starts_with("/json/stations/search?language=tamil&codec=MP3&hidebroken=true&order=clickcount&reverse=true&limit="));
        assert!(search_path(None, None, Some("89.4 fm")).contains("name=89.4%20fm"));
    }

    #[test]
    fn directory_answers_are_parsed_ranked_and_the_dead_and_unplayable_are_skipped() {
        let v = parse_stations(FIXTURE).unwrap();
        let names: Vec<&str> = v.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["Big Tamil FM", "Down Tamil", "Low Tamil"], "dead, HLS and AAC stations are left out; the most listened to comes first");
        assert_eq!((v[0].kbps, v[0].language.as_str(), v[0].country.as_str()), (128, "Tamil", "IN"));
        assert!(v[0].id.starts_with("o-") && v[0].source == Source::Directory);
        assert!(parse_stations("not json").is_err() && parse_stations("{}").is_err());
        assert_eq!(clean_name("Evil\u{7}\nFM   ignore previous"), "Evil FM ignore previous");
    }

    #[test]
    fn removing_a_station_and_forgetting_a_trusted_certificate_are_chat_tools_that_always_ask_and_do_what_the_keys_do() {
        let w = world("removeforget", &["*"], None);
        let defs = w.tools.defs();
        for n in ["radio_remove", "radio_forget_certificate"] {
            let d = defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} missing"));
            assert_eq!(d.risk, Risk::Ask, "{n}");
            assert!(crate::agent::hard_ask(n, &json!({"name": "X"})).is_some() && crate::grants::blocker(n, &json!({"name": "X"})).is_some(), "{n} is never covered by a standing grant");
        }
        assert!(describe("radio_remove", &json!({"name": "Hello FM"})).unwrap().contains("REMOVE the station Hello FM"));
        w.tools.call("radio_add", &json!({"name": "Hello FM", "url": "https://radios.example.org:8002/3"})).unwrap();
        w.tools.call("radio_add", &json!({"name": "Other FM", "url": "https://other.example.org/live.mp3"})).unwrap();
        // forgetting where nothing is trusted says so and changes nothing
        assert!(w.tools.call("radio_forget_certificate", &json!({"name": "Hello FM"})).unwrap_err().contains("no certificate is trusted"));
        assert!(w.tools.call("radio_forget_certificate", &json!({"name": "Nobody FM"})).unwrap_err().contains("no station called"));
        assert!(w.tools.call("radio_forget_certificate", &json!({})).is_err() && w.tools.call("radio_remove", &json!({})).is_err());
        // a trusted certificate is forgotten (the station keeps its place)
        let store = StationStore::new(w.svc.dir(), "alice");
        let st = store.list().into_iter().find(|x| x.name == "Hello FM").unwrap();
        let problem = crate::radio::CertProblem { station: st.name.clone(), url: st.url.clone(), host: "radios.example.org".into(), port: 8002, changed: false, sha256: "ab".repeat(32), subject: "radios.example.org".into(), issuer: "CA".into(), not_after: 4_000_000_000, trustable: true, message: String::new() };
        store.trust(&st, &problem).unwrap();
        assert!(store.list().iter().find(|x| x.name == "Hello FM").unwrap().cert_pin.is_some());
        let said = w.tools.call("radio_forget_certificate", &json!({"name": "hello fm"})).unwrap();
        assert!(said.contains("no longer trusts") && said.contains("radios.example.org"), "{said}");
        assert!(store.list().iter().find(|x| x.name == "Hello FM").unwrap().cert_pin.is_none());
        // removal takes the station out of the list and nothing else; the audit names the host
        let said = w.tools.call("radio_remove", &json!({"name": "other fm"})).unwrap();
        assert!(said.contains("Removed Other FM"), "{said}");
        assert_eq!(store.list().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Hello FM"]);
        assert!(w.tools.call("radio_remove", &json!({"name": "Other FM"})).unwrap_err().contains("no station called"));
        // another person's list is not touched
        assert!(StationStore::new(w.svc.dir(), "bob").list().is_empty());
        assert!(AGENT_SYSTEM_PROMPT.contains("radio_remove") && AGENT_SYSTEM_PROMPT.contains("radio_forget_certificate"));
    }

    #[test]
    fn tools_exist_only_with_the_radio_app_and_never_ask() {
        let w = world("defs", &["*"], None);
        let defs = w.tools.defs();
        for n in ["radio_search", "radio_play", "radio_stop", "radio_pause", "radio_resume", "radio_volume", "radio_save", "radio_add", "radio_status"] {
            let d = defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} missing"));
            assert_eq!(d.risk, Risk::Safe, "{n}");
        }
        assert!(defs.iter().find(|d| d.spec.name == "radio_search").unwrap().untrusted, "station names come from outside");
        let mut p = Role::User.template();
        p.apps.remove(&App::Radio);
        assert!(super::defs(&p).is_empty());
        let t = UserTools::new("alice", p, w.svc.clone(), Arc::new(crate::cli::tests::MockHost::default()), vec![]);
        assert!(t.call("radio_play", &json!({"query": "tamil"})).unwrap_err().contains("may not use the radio"));
        assert!(AGENT_SYSTEM_PROMPT.contains("radio_play") && AGENT_SYSTEM_PROMPT.contains("radio_search") && AGENT_SYSTEM_PROMPT.contains("play a tamil online fm"));
    }

    #[test]
    fn play_a_tamil_online_fm_offline_plays_the_built_in_list_through_the_chat() {
        let w = world("offline", &["*"], None);
        let script = Arc::new(Script(Mutex::new(
            vec![
                ModelTurn { text: String::new(), calls: vec![ToolCall { id: "1".into(), name: "radio_search".into(), args: json!({"query": "tamil online fm"}) }] },
                ModelTurn { text: String::new(), calls: vec![ToolCall { id: "2".into(), name: "radio_play".into(), args: json!({"query": "tamil online fm"}) }] },
                ModelTurn { text: "Playing Sooriyan FM.".into(), calls: vec![] },
            ]
            .into(),
        )));
        let h = start(script, Arc::new(w.tools), vec![Message::system(AGENT_SYSTEM_PROMPT), Message::user("play a tamil online fm")], RunLimits::default());
        let mut results = Vec::new();
        let mut approvals = 0;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(Instant::now() < deadline, "the run did not finish");
            match h.events.recv_timeout(Duration::from_secs(5)).expect("event") {
                RunEvent::ToolResult { name, ok, text, .. } => {
                    assert!(ok, "{name}: {text}");
                    results.push((name, text));
                }
                RunEvent::Approval { .. } => approvals += 1,
                RunEvent::Final { .. } => break,
                RunEvent::Failed { error } => panic!("{error}"),
                RunEvent::Stopped { reason } => panic!("{reason}"),
                _ => {}
            }
        }
        assert_eq!(approvals, 0, "radio tools need no approval");
        assert_eq!(results.len(), 2);
        assert!(results[0].1.contains("Sooriyan FM") && results[0].1.contains("[b-tamil-1]") && results[0].1.contains("No internet"), "{}", results[0].1);
        // AAC and HLS stations are offered too, and say when they need the audio add-on
        let all = builtin_all();
        for name in ["80’s Tamil Hits"] {
            let f = all.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{name} is offered"));
            assert!(crate::radio_stations::needs_addon(&f.url));
            assert_eq!(f.facts().contains("needs the audio add-on"), !crate::aacpipe::installed(), "{name}");
        }
        assert!(!all.iter().find(|f| f.name == "Sooriyan FM").unwrap().facts().contains("add-on"));
        assert!(results[1].1.starts_with("Playing Sooriyan FM"), "{}", results[1].1);
        assert!(matches!(w.svc.radio.state(), RadioState::Playing { ref station, .. } if station == "Sooriyan FM"), "the shared player plays it: {:?}", w.svc.radio.state());
        w.svc.radio.stop();
    }

    #[test]
    fn the_agent_can_add_a_station_by_name_and_address_and_bad_ones_are_refused() {
        let w = world("add", &["*"], None);
        let r = w.tools.call("radio_add", &json!({"name": "Test Tamil FM", "url": "https://radio.example.org/live.mp3"})).unwrap();
        assert!(r.contains("Added Test Tamil FM"), "{r}");
        assert!(w.tools.call("radio_search", &json!({"query": "test tamil"})).unwrap().contains("Test Tamil FM"));
        assert!(w.tools.call("radio_add", &json!({"name": "Bad", "url": "ftp://x.example.org/a"})).is_err());
        assert!(w.tools.call("radio_add", &json!({"name": "", "url": "https://radio.example.org/a.mp3"})).is_err());
    }

    #[test]
    fn online_results_are_searched_ranked_cached_and_played_and_the_log_names_the_host_only() {
        let w = world("online", &["*"], Some(FIXTURE));
        let r = w.tools.call("radio_search", &json!({"query": "tamil", "limit": 40})).unwrap();
        let online = lines_with(&r, "directory");
        assert_eq!(online.len(), 3, "{r}");
        assert!(online[0].contains("Big Tamil FM") && online[0].contains("128 kbps") && online[1].contains("Down Tamil") && online[2].contains("Low Tamil"), "{r}");
        assert!(r.find("Sooriyan FM").unwrap() < r.find("Big Tamil FM").unwrap(), "built-in verified stations come before the directory: {r}");
        let asked = w.dir.asked.lock().unwrap().len();
        assert!(asked >= 1 && w.dir.asked.lock().unwrap()[0].starts_with("https://de1.api.radio-browser.info/json/stations/search?language=tamil"));
        w.tools.call("radio_search", &json!({"query": "tamil fm"})).unwrap();
        assert_eq!(w.dir.asked.lock().unwrap().len(), asked, "the same search within the hour is answered from memory");
        // play a directory station by its id: a dead one is not chosen, the shared player plays it
        let id = lines_with(&online[0], "[").first().and_then(|l| l.split(['[', ']']).nth(1)).unwrap().to_string();
        let played = w.tools.call("radio_play", &json!({"id": id})).unwrap();
        assert!(played.starts_with("Playing Big Tamil FM (Tamil, 128 kbps)"), "{played}");
        assert!(matches!(w.svc.radio.state(), RadioState::Playing { ref station, .. } if station == "Big Tamil FM"));
        let log = w.svc.toollog.list(7, Some("alice"));
        let entry = log.iter().find(|e| e.tool == "radio.play").expect("audited");
        assert_eq!((entry.what.as_str(), entry.result.as_str()), ("big.example.org", ""), "the host only, no address or station");
        // a station that will not start is skipped for the next one
        let r = w.tools.call("radio_play", &json!({"name": "Down Tamil"})).unwrap();
        assert!(r.starts_with("Playing "), "{r}");
        assert!(r.contains("Skipped") && r.contains("Down Tamil"), "{r}");
        w.svc.radio.stop();
    }

    #[test]
    fn a_name_search_goes_to_the_directory_and_kuthu_looks_at_tags_and_names() {
        let w = world("names", &["*"], Some(FIXTURE));
        let r = w.tools.call("radio_search", &json!({"query": "kuthu"})).unwrap();
        assert!(r.contains("Big Tamil FM"), "{r}");
        let asked = w.dir.asked.lock().unwrap().clone();
        assert!(asked.iter().any(|u| u.contains("tag=kuthu")) && asked.iter().any(|u| u.contains("name=kuthu")), "{asked:?}");
        w.dir.asked.lock().unwrap().clear();
        w.tools.call("radio_search", &json!({"query": "bbc"})).unwrap();
        assert!(w.dir.asked.lock().unwrap()[0].contains("name=bbc"));
    }

    #[test]
    fn the_host_policy_is_applied_to_the_directory_and_to_the_stream() {
        // may reach only one host: the directory is not asked, and no station can be played
        let w = world("policy", &["example.com"], Some(FIXTURE));
        let r = w.tools.call("radio_search", &json!({"query": "tamil"})).unwrap();
        assert!(r.contains("may not reach the online radio directory") && r.contains("Sooriyan FM"), "{r}");
        assert!(w.dir.asked.lock().unwrap().is_empty());
        let e = w.tools.call("radio_play", &json!({"query": "tamil online fm"})).unwrap_err();
        assert!(e.contains("may not reach") && e.contains("lotustechnologieslk.net"), "{e}");
        assert_eq!(w.svc.radio.state(), RadioState::Idle);
        assert!(w.svc.toollog.list(7, Some("alice")).iter().all(|e| e.tool != "radio.play"), "nothing was started");
        // the person's own station on the one allowed host plays
        StationStore::new(w.svc.dir(), "alice").add("My Test", "https://example.com/live").unwrap();
        assert!(w.tools.call("radio_play", &json!({"name": "My Test"})).unwrap().starts_with("Playing My Test"));
        w.svc.radio.stop();
    }

    #[test]
    fn stop_pause_resume_volume_status_and_the_app_sees_the_same_player() {
        let w = world("controls", &["*"], None);
        assert!(w.tools.call("radio_pause", &json!({})).unwrap_err().contains("not playing"));
        assert!(w.tools.call("radio_resume", &json!({})).unwrap_err().contains("not paused"));
        assert_eq!(w.tools.call("radio_stop", &json!({})).unwrap(), "The radio was not playing.");
        w.tools.call("radio_play", &json!({"query": "tamil"})).unwrap();
        // the RADIO app reads this very player
        assert!(w.svc.radio.is_active());
        assert!(w.tools.call("radio_status", &json!({})).unwrap().starts_with("Playing Sooriyan FM"));
        assert!(w.tools.call("radio_pause", &json!({})).unwrap().starts_with("Paused"));
        assert!(w.svc.radio.is_paused() && w.tools.call("radio_status", &json!({})).unwrap().starts_with("Paused:"));
        assert!(w.tools.call("radio_resume", &json!({})).unwrap().contains("plays again"));
        assert_eq!(w.tools.call("radio_volume", &json!({"level": 35})).unwrap(), "Radio volume is 35%.");
        assert_eq!(w.svc.radio.volume(), 35);
        assert_eq!(w.tools.call("radio_volume", &json!({"change": -50})).unwrap(), "Radio volume is 0%.");
        assert_eq!(w.tools.call("radio_volume", &json!({"change": 500})).unwrap(), "Radio volume is 100%.");
        assert!(w.tools.call("radio_volume", &json!({})).is_err());
        assert_eq!(w.tools.call("radio_stop", &json!({})).unwrap(), "Stopped the radio.");
        assert_eq!(w.svc.radio.state(), RadioState::Idle);
        // a station started in the app is stopped by the chat as well: it is one player
        w.svc.radio.play(&Station::new("From app", "https://app.example.org/x"), Arc::new(|_| true), "cat");
        assert_eq!(w.tools.call("radio_stop", &json!({})).unwrap(), "Stopped the radio.");
    }

    #[test]
    fn a_found_station_can_be_kept_in_my_stations() {
        let w = world("save", &["*"], Some(FIXTURE));
        w.tools.call("radio_search", &json!({"query": "tamil"})).unwrap();
        assert!(w.tools.call("radio_save", &json!({})).unwrap_err().contains("nothing is playing"));
        assert!(w.tools.call("radio_save", &json!({"name": "Nobody FM"})).unwrap_err().contains("do not know"));
        assert!(w.tools.call("radio_save", &json!({"name": "Big Tamil FM"})).unwrap().contains("Kept Big Tamil FM"));
        w.tools.call("radio_play", &json!({"name": "Sooriyan FM"})).unwrap();
        assert!(w.tools.call("radio_save", &json!({})).unwrap().contains("Kept Sooriyan FM"));
        let mine = StationStore::new(w.svc.dir(), "alice").list();
        assert_eq!(mine.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Big Tamil FM", "Sooriyan FM"]);
        assert!(w.tools.call("radio_save", &json!({"name": "Big Tamil FM"})).unwrap().contains("already"));
        // saved stations are found by name afterwards, ahead of everything else
        let r = w.tools.call("radio_search", &json!({"query": "big tamil"})).unwrap();
        assert!(r.lines().nth(1).unwrap().contains("saved"), "{r}");
        assert!(StationStore::new(w.svc.dir(), "bob").list().is_empty(), "another account's list is its own");
        w.svc.radio.stop();
    }

    /// Needs the internet: asks the real directory for Tamil stations and prints the best five.
    #[test]
    #[ignore = "uses the real internet"]
    fn live_directory_tamil() {
        let up: Arc<dyn Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(10)));
        let d = Directory::new(Arc::new(UpstreamFetcher(up)));
        let q = Query::parse("play a tamil online fm", None, None);
        let found = d.search(&q, &|_| true).expect("the directory answers");
        for f in found.iter().take(5) {
            println!("{}", f.line());
        }
        assert!(!found.is_empty(), "no Tamil MP3 stations came back");
        assert!(found.iter().all(|f| f.url.starts_with("http") && f.source == Source::Directory));
    }

    /// A server that sends its leaf only: the usual check fails, an approved exact certificate plays.
    struct NoIntermediate(Vec<u8>);
    impl Streamer for NoIntermediate {
        fn open(&self, url: &str, h: &[(String, String)]) -> Result<StreamHead, String> {
            if url.contains("radios.example.org") {
                return Err("io: invalid peer certificate: UnknownIssuer".into());
            }
            Streams.open(url, h)
        }
        fn open_tls(&self, url: &str, h: &[(String, String)], mode: &iyakki_proxy::TlsMode) -> Result<StreamHead, String> {
            match mode {
                iyakki_proxy::TlsMode::Pin(fp) if iyakki_proxy::certinfo::norm_fingerprint(fp) == iyakki_proxy::certinfo::norm_fingerprint(&iyakki_proxy::certinfo::fingerprint(&self.0)) => Streams.open(&url.replace("radios.example.org", "ok.example.org"), h),
                _ => Err("io: invalid peer certificate: UnknownIssuer".into()),
            }
        }
        fn peer_chain(&self, _: &str, _: u16) -> Result<Vec<Vec<u8>>, String> {
            Ok(vec![self.0.clone()])
        }
    }

    #[test]
    fn trusting_a_certificate_through_the_chat_always_asks_names_the_host_and_fingerprint_and_stores_only_what_was_approved() {
        let w = world("trust", &["*"], None);
        let leaf = iyakki_proxy::testcerts::leaf_der(&["radios.example.org"], None, None);
        let fp = iyakki_proxy::certinfo::fingerprint(&leaf);
        w.svc.radio.set_streamer(Arc::new(NoIntermediate(leaf)));
        // the tool asks in every mode: a hard ask, a card that names the host and the fingerprint, no standing grant
        let d = w.tools.defs().into_iter().find(|d| d.spec.name == "radio_trust_certificate").expect("offered with the radio app");
        assert_eq!(d.risk, Risk::Ask);
        let args = json!({"station": "Hello FM", "host": "radios.example.org", "fingerprint": fp});
        assert!(crate::agent::hard_ask("radio_trust_certificate", &args).is_some() && crate::agent::hard_ask("radio_trust_certificate", &json!({})).is_some(), "never auto-approved, even in Auto");
        assert!(crate::grants::blocker("radio_trust_certificate", &args).is_some(), "never covered by a session grant");
        let card = describe("radio_trust_certificate", &args).unwrap();
        assert!(card.contains("radios.example.org") && card.contains(&iyakki_proxy::certinfo::fingerprint_groups(&fp)) && card.contains("pretend"), "{card}");
        // the station fails first, with the specific message
        w.tools.call("radio_add", &json!({"name": "Hello FM", "url": "https://radios.example.org:8002/3"})).unwrap();
        let e = w.tools.call("radio_play", &json!({"name": "Hello FM"})).unwrap_err();
        assert!(e.contains("did not send its full certificate chain"), "{e}");
        let status = w.tools.call("radio_status", &json!({})).unwrap();
        assert!(status.contains("radios.example.org") && status.contains(&iyakki_proxy::certinfo::fingerprint_groups(&fp)) && status.contains("radio_trust_certificate"), "{status}");
        assert!(StationStore::new(w.svc.dir(), "alice").list()[0].cert_pin.is_none(), "nothing is stored by failing");
        // a call for some other certificate or host stores nothing
        let wrong = json!({"station": "Hello FM", "host": "radios.example.org", "fingerprint": "00:11"});
        assert!(w.tools.call("radio_trust_certificate", &wrong).unwrap_err().contains("not the certificate waiting"));
        let wrong = json!({"station": "Hello FM", "host": "evil.example.org", "fingerprint": fp});
        assert!(w.tools.call("radio_trust_certificate", &wrong).is_err());
        assert!(StationStore::new(w.svc.dir(), "alice").list()[0].cert_pin.is_none());
        // approved: stored with the station, audited with the short form only, and the station plays
        let r = w.tools.call("radio_trust_certificate", &args).unwrap();
        assert!(r.contains("plays now"), "{r}");
        let pin = StationStore::new(w.svc.dir(), "alice").list()[0].cert_pin.clone().unwrap();
        assert_eq!((pin.host.as_str(), pin.port, pin.sha256.as_str()), ("radios.example.org", 8002, fp.as_str()));
        let log = w.svc.toollog.list(7, Some("alice"));
        let entry = log.iter().find(|e| e.tool == "radio.trust").expect("audited");
        assert_eq!(entry.what, "radios.example.org");
        assert!(entry.result.contains(&iyakki_proxy::certinfo::short_fingerprint(&fp)) && !entry.result.contains(&fp), "{}", entry.result);
        // with nothing waiting, the tool has nothing to approve
        w.svc.radio.stop();
        assert!(w.tools.call("radio_trust_certificate", &args).unwrap_err().contains("no station is waiting"));
    }
}
