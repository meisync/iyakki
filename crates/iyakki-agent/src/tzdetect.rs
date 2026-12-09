//! Detect the time zone automatically (Settings → Time, "Detect automatically"): opt-in, because it asks an internet service
//! which zone the machine's **public IP address** is in. Off by default; while it is on, the zone is looked up when it is switched
//! on, after sign-in and then every [`RECHECK_SECS`], and only a real zone name this machine knows is ever applied. Choosing a zone
//! by hand switches it off.
//!
//! The services are asked in order ([`SOURCES`]); each answer is checked ([`valid_zone_name`], then the zone must load from the
//! zone files or the built-in table). The HTTP call is a parameter ([`detect`] takes a fetch function), so the tests never use the
//! network; the real one goes through the services' own HTTPS client ([`fetch_with`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use iyakki_proxy::Upstream;
pub use iyakki_shared::tzdetect::{RECHECK_SECS, RETRY_SECS, apply, due};
pub use iyakki_shared::tzdetect::{EXPLAIN};


/// How a service answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The body is the zone name.
    Plain,
    /// The body is JSON with the zone in this field.
    Json(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: &'static str,
    pub url: &'static str,
    pub answer: Answer,
}

/// Asked in this order, key-less and https only. Each sees the public IP address of this network (that is how it knows); nothing else is sent.
/// This list is the one place the hosts are named: the lookup goes through the services' own HTTPS client ([`fetch_with`]) and nowhere else.
pub const SOURCES: &[Source] = &[
    Source { name: "ipapi.co", url: "https://ipapi.co/timezone/", answer: Answer::Plain },
    Source { name: "worldtimeapi.org", url: "https://worldtimeapi.org/api/ip", answer: Answer::Json("timezone") },
    Source { name: "ipinfo.io", url: "https://ipinfo.io/timezone", answer: Answer::Plain },
    Source { name: "ipwhois.app", url: "https://ipwhois.app/json/", answer: Answer::Json("timezone") },
    Source { name: "geojs.io", url: "https://get.geojs.io/v1/ip/geo.json", answer: Answer::Json("timezone") },
];


/// A zone name as the zone database writes them: `Area/Place[/Sub]` or `UTC`, letters, digits, `_`, `-`, `+`, no `..`.
pub fn valid_zone_name(s: &str) -> bool {
    let s = s.trim();
    if s == "UTC" {
        return true;
    }
    !s.is_empty() && s.len() <= 64 && s.contains('/') && !s.contains("..") && !s.starts_with('/') && !s.ends_with('/') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/'))
}

/// The zone in a service's answer, if it gave a well-formed one.
pub fn parse_answer(a: Answer, body: &str) -> Option<String> {
    let z = match a {
        Answer::Plain => body.trim().to_string(),
        Answer::Json(field) => serde_json::from_str::<serde_json::Value>(body).ok()?.get(field)?.as_str()?.trim().to_string(),
    };
    valid_zone_name(&z).then_some(z)
}

/// Ask the services in order; the first one that names a zone this machine knows (`known`) wins: `(zone, service)`. A rate limit (HTTP 429), a reset or
/// a bad answer is never final: the next service is asked. The failure is one short line for the person ([`short_failure`]); the sources and their
/// reasons are in [`detect_traced`]'s trail, for the audit log only.
pub fn detect(fetch: &dyn Fn(&str) -> Result<String, String>, known: &dyn Fn(&str) -> bool) -> Result<(String, &'static str), String> {
    detect_traced(fetch, known).0
}

/// [`detect`] and the trail of what each failed source said (`"ipapi.co: HTTP 429"`), in the order asked.
pub fn detect_traced(fetch: &dyn Fn(&str) -> Result<String, String>, known: &dyn Fn(&str) -> bool) -> (Result<(String, &'static str), String>, Vec<String>) {
    let mut why = Vec::new();
    for s in SOURCES {
        match fetch(s.url) {
            Ok(body) => match parse_answer(s.answer, &body) {
                Some(z) if known(&z) => return (Ok((z, s.name)), why),
                Some(z) => why.push(format!("{}: {z} is not a zone this machine knows", s.name)),
                None => why.push(format!("{}: no time zone in the answer", s.name)),
            },
            Err(e) => why.push(format!("{}: {e}", s.name)),
        }
    }
    (Err(short_failure(&why)), why)
}

/// The one short line a failed lookup ends in: a reason without source names, addresses or error text, and what to do next.
pub fn short_failure(trail: &[String]) -> String {
    let reason = if trail.iter().any(|t| t.contains("429")) {
        "the lookup services are busy"
    } else if trail.iter().any(|t| t.contains("is not a zone this machine knows")) {
        "the zone found is not one this machine has"
    } else {
        "no lookup service answered"
    };
    format!("Could not detect: {reason}. Pick your zone from the list.")
}

/// The real fetch: a GET through the given HTTPS client, only a 200 with a short body counts.
pub fn fetch_with(up: Arc<dyn Upstream>) -> impl Fn(&str) -> Result<String, String> {
    move |url: &str| {
        let r = up.request("GET", url, &[("Accept".into(), "application/json, text/plain".into()), ("User-Agent".into(), format!("IYAKKI/{}", crate::relinfo::VERSION))], &[])?;
        if r.status != 200 {
            return Err(format!("HTTP {}", r.status));
        }
        if r.body.len() > 16 * 1024 {
            return Err("the answer is too long".into());
        }
        Ok(String::from_utf8_lossy(&r.body).into_owned())
    }
}

/// A zone this machine can show (zone files, else the built-in table).
pub fn known_zone(name: &str) -> bool {
    crate::clock::Zone::named(name).is_some()
}



static BUSY: AtomicBool = AtomicBool::new(false);

/// How long the core waits for the two services together before it gives up and says so in the settings note.
pub const LOOKUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Run `f` on a thread of its own and wait at most `d` for its value; `None` when it did not answer in time (the thread is left to finish by itself).
pub(crate) fn within<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, d: std::time::Duration) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("iyakki-tzfetch".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .ok()?;
    rx.recv_timeout(d).ok()
}

/// The zones found by lookups the screen asked for, one per person's services (the key is the services' data folder): taken once.
static RESULTS: std::sync::Mutex<Vec<(std::path::PathBuf, String)>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn store_result(key: &std::path::Path, zone: &str) {
    if let Ok(mut r) = RESULTS.lock() {
        r.retain(|(k, _)| k != key);
        r.push((key.to_path_buf(), zone.to_string()));
    }
}

/// The zone a lookup found for these services, once (then cleared).
pub fn take_result(key: &std::path::Path) -> Option<String> {
    let mut r = RESULTS.lock().ok()?;
    let at = r.iter().position(|(k, _)| k == key)?;
    Some(r.remove(at).1)
}

/// The lookup of the screen's two calls: as `refresh_in_background`, and the zone it found is kept for `take_result` instead of being told to a closure.
pub fn lookup_start(svc: &Arc<crate::services::Services>, force: bool) -> bool {
    let key = svc.dir().to_path_buf();
    refresh_in_background(svc, force, Arc::new(move |z: &str| store_result(&key, z)))
}

/// Look the zone up on a thread of its own when it is due (or now, with `force`), and save it. `on_change` is told the new zone
/// (the shell applies it to the process-wide clock). Does nothing while a lookup is running or when automatic is off.
pub fn refresh_in_background(svc: &Arc<crate::services::Services>, force: bool, on_change: Arc<dyn Fn(&str) + Send + Sync>) -> bool {
    let t = match svc.settings.lock() {
        Ok(s) => s.get().time.clone(),
        Err(_) => return false,
    };
    let now = crate::clock::now_unix();
    if !t.zone_auto || !(force || due(&t, now)) {
        return false;
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return false;
    }
    let svc = svc.clone();
    let spawned = std::thread::Builder::new().name("iyakki-tzdetect".into()).spawn(move || {
        let up = svc.quick_upstream();
        // the services may hang: the lookup has its own time limit, and the flag is freed either way
        let traced = within(move || detect_traced(&fetch_with(up), &known_zone), LOOKUP_TIMEOUT);
        let (r, trail) = traced.unwrap_or_else(|| (Err("Could not detect: no lookup service answered in time. Pick your zone from the list.".to_string()), vec!["all: no answer in time".to_string()]));
        // the sources and their reasons go to the audit log only (never an IP address: none is known here)
        if !trail.is_empty() {
            svc.k3sdev.audit_line("", "settings.time.detect.sources", &trail.join("; "));
        }
        let mut changed = None;
        if let Ok(mut s) = svc.settings.lock() {
            let _ = s.update(|st| changed = apply(&mut st.time, &r, crate::clock::now_unix()));
        }
        if let Some(z) = changed {
            on_change(&z);
        }
        BUSY.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_names_are_checked_before_anything_is_applied() {
        for ok in ["Asia/Kolkata", "America/Argentina/Buenos_Aires", "UTC", "Etc/GMT+5", "America/Port-au-Prince"] {
            assert!(valid_zone_name(ok), "{ok}");
        }
        for bad in ["", "Kolkata", "../etc/passwd", "/etc/localtime", "Asia/Kol kata", "Asia/<script>", "Europe/", &"A/".repeat(40)] {
            assert!(!valid_zone_name(bad), "{bad}");
        }
        assert_eq!(parse_answer(Answer::Plain, "Asia/Kolkata\n").as_deref(), Some("Asia/Kolkata"));
        assert_eq!(parse_answer(Answer::Plain, "<html>rate limited</html>"), None);
        assert_eq!(parse_answer(Answer::Json("timezone"), r#"{"timezone":"Europe/Paris","utc_offset":"+02:00"}"#).as_deref(), Some("Europe/Paris"));
        assert_eq!(parse_answer(Answer::Json("timezone"), r#"{"error":true}"#), None);
        assert_eq!(parse_answer(Answer::Json("timezone"), "not json"), None);
    }

    #[test]
    fn the_first_service_with_a_known_zone_wins_and_failures_fall_through_with_reasons() {
        let known = |z: &str| z != "Mars/Olympus_Mons";
        let asked = std::cell::RefCell::new(Vec::new());
        let fetch = |url: &str| -> Result<String, String> {
            asked.borrow_mut().push(url.to_string());
            if url.contains("ipapi") { Err("offline".into()) } else { Ok(r#"{"timezone":"Asia/Kolkata"}"#.into()) }
        };
        assert_eq!(detect(&fetch, &known).unwrap(), ("Asia/Kolkata".to_string(), "worldtimeapi.org"));
        assert_eq!(asked.borrow().len(), 2);
        let first = |_: &str| -> Result<String, String> { Ok("Europe/Berlin".into()) };
        assert_eq!(detect(&first, &known).unwrap().1, "ipapi.co");
        let unknown = |url: &str| -> Result<String, String> { if url.contains("ipapi") { Ok("Mars/Olympus_Mons".into()) } else { Err("HTTP 429".into()) } };
        let e = detect(&unknown, &known).unwrap_err();
        assert!(e.starts_with("Could not detect: ") && e.ends_with("Pick your zone from the list."), "{e}");
    }

    #[test]
    fn there_are_at_least_four_https_sources_and_every_name_is_unique() {
        assert!(SOURCES.len() >= 4, "{SOURCES:?}");
        assert!(SOURCES.iter().all(|s| s.url.starts_with("https://") && s.url.contains(s.name)), "key-less https only");
        let mut n: Vec<&str> = SOURCES.iter().map(|s| s.name).collect();
        n.sort();
        n.dedup();
        assert_eq!(n.len(), SOURCES.len());
        assert_eq!(&SOURCES[0].name, &"ipapi.co");
        assert_eq!(&SOURCES[1].name, &"worldtimeapi.org");
    }

    #[test]
    fn a_429_or_a_reset_means_try_the_next_source_and_the_third_one_answers() {
        let known = |_: &str| true;
        let asked = std::cell::RefCell::new(Vec::new());
        let fetch = |url: &str| -> Result<String, String> {
            asked.borrow_mut().push(url.to_string());
            if url.contains("ipapi.co") {
                Err("HTTP 429".into())
            } else if url.contains("worldtimeapi.org") {
                Err("io: Connection reset by peer (os error 104)".into())
            } else if url.contains(SOURCES[2].name) {
                Ok(if SOURCES[2].answer == Answer::Plain { "Asia/Kolkata".to_string() } else { r#"{"timezone":"Asia/Kolkata"}"#.to_string() })
            } else {
                Err("not reached".into())
            }
        };
        let (r, trail) = detect_traced(&fetch, &known);
        assert_eq!(r.unwrap(), ("Asia/Kolkata".to_string(), SOURCES[2].name));
        assert_eq!(asked.borrow().len(), 3, "429 and a reset are not final: the next source is asked");
        assert_eq!(trail.len(), 2);
        assert!(trail[0].starts_with("ipapi.co: ") && trail[0].contains("429") && trail[1].starts_with("worldtimeapi.org: "), "the audit trail names each source: {trail:?}");
    }

    #[test]
    fn when_every_source_fails_the_person_gets_one_short_line_without_source_names_or_error_text() {
        let known = |_: &str| true;
        let busy = |_: &str| -> Result<String, String> { Err("HTTP 429".into()) };
        let e = detect(&busy, &known).unwrap_err();
        assert_eq!(e, "Could not detect: the lookup services are busy. Pick your zone from the list.");
        let down = |_: &str| -> Result<String, String> { Err("io: Connection reset by peer (os error 104)".into()) };
        let e = detect(&down, &known).unwrap_err();
        assert_eq!(e, "Could not detect: no lookup service answered. Pick your zone from the list.");
        assert!(!e.contains("ipapi") && !e.contains("reset") && !e.contains("os error"));
        let junk = |_: &str| -> Result<String, String> { Ok("<html>hello</html>".into()) };
        assert!(detect(&junk, &known).unwrap_err().starts_with("Could not detect: "));
        let (_, trail) = detect_traced(&busy, &known);
        assert_eq!(trail.len(), SOURCES.len(), "one audit entry per source");
    }

    #[test]
    fn a_result_is_applied_only_while_automatic_is_on_and_lookups_come_due_again() {
        let mut t = crate::settings::TimeSettings { zone_auto: true, zone: "UTC".into(), ..Default::default() };
        assert!(due(&t, 1_000_000), "never looked up");
        assert_eq!(apply(&mut t, &Ok(("Asia/Kolkata".into(), "ipapi.co")), 1_000_000).as_deref(), Some("Asia/Kolkata"));
        assert_eq!((t.zone.as_str(), t.zone_note.as_str(), t.zone_checked_at), ("Asia/Kolkata", "ipapi.co: Asia/Kolkata", 1_000_000));
        assert!(!due(&t, 1_000_000 + 60));
        assert!(due(&t, 1_000_000 + RECHECK_SECS));
        assert_eq!(apply(&mut t, &Ok(("Asia/Kolkata".into(), "ipapi.co")), 1_000_100), None, "the same zone is no change");
        // a failure keeps the zone, says why, and comes due sooner
        assert_eq!(apply(&mut t, &Err("Could not detect the time zone (offline)".into()), 2_000_000), None);
        assert_eq!(t.zone, "Asia/Kolkata");
        assert!(due(&t, 2_000_000 + RETRY_SECS) && !due(&t, 2_000_000 + 60));
        // off: never due, and a late answer does not change the hand-picked zone
        t.zone_auto = false;
        t.zone = "Europe/Paris".into();
        assert!(!due(&t, i64::MAX / 2));
        assert_eq!(apply(&mut t, &Ok(("Asia/Tokyo".into(), "ipapi.co")), 3_000_000), None);
        assert_eq!(t.zone, "Europe/Paris");
    }

    #[test]
    fn the_real_fetch_only_accepts_a_short_200() {
        struct Up(u16, usize);
        impl Upstream for Up {
            fn request(&self, m: &str, _u: &str, _h: &[(String, String)], _b: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
                assert_eq!(m, "GET");
                Ok(iyakki_proxy::UpstreamResponse { status: self.0, body: vec![b'a'; self.1] })
            }
        }
        assert!(fetch_with(Arc::new(Up(200, 12)))("https://x").is_ok());
        assert_eq!(fetch_with(Arc::new(Up(429, 12)))("https://x").unwrap_err(), "HTTP 429");
        assert!(fetch_with(Arc::new(Up(200, 20_000)))("https://x").is_err());
    }

    #[test]
    fn a_lookup_that_answers_in_time_gives_its_value_and_one_that_hangs_gives_none() {
        assert_eq!(within(|| 7, std::time::Duration::from_secs(5)), Some(7));
        let (hold, gate) = std::sync::mpsc::channel::<()>();
        assert_eq!(within(move || { let _ = gate.recv(); 1 }, std::time::Duration::from_millis(50)), None);
        // `within` came back with None while the lookup still waits on its gate: the deadline ended the wait
        drop(hold);
    }

    #[test]
    fn a_found_zone_is_kept_per_person_and_taken_once() {
        let (a, b) = (std::path::Path::new("/tzd-test/a"), std::path::Path::new("/tzd-test/b"));
        assert_eq!(take_result(a), None);
        store_result(a, "Asia/Kolkata");
        assert_eq!(take_result(b), None, "another person's services see it");
        assert_eq!(take_result(a).as_deref(), Some("Asia/Kolkata"));
        assert_eq!(take_result(a), None, "taken once");
    }

    #[test]
    fn nothing_happens_in_the_background_while_automatic_is_off() {
        let d = std::env::temp_dir().join(format!("iyakki-tzd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        struct Never;
        impl Upstream for Never {
            fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
                panic!("no network in tests");
            }
        }
        let up: Arc<dyn Upstream> = Arc::new(Never);
        let svc = crate::services::Services::open(&d, up.clone(), up).unwrap();
        assert!(!refresh_in_background(&svc, true, Arc::new(|_| {})), "off: no lookup even when forced");
        let _ = std::fs::remove_dir_all(&d);
    }
}
