//! The core's web engine for the Browser tile (KI-1095, `docs/development/WEB-ENGINE-SERVED-PLAN.md`): the data calls the tile asks and the start of
//! one engine session. It is the one place that turns "this person wants a page in the full engine" into a helper program, a profile folder and an
//! environment. The core serves it over the UI socket (`iyakki_ui_rpc::served_webengine`); the old non-split build and the dev thread call it
//! in process through the host probe. Boundary: this file starts the helper through `iyakki_webview` (no shell, own process group, small
//! environment), as `webengine.rs` always has (BOUNDARY.md, "web engine").

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use iyakki_agent_api::{EngineSpec, EngineStatus, GraphicsFallback, WebEngineHost, MAX_TUNING, MAX_TUNING_VALUE, TUNING_NAMES};
use iyakki_sec::policy::Policy;
use iyakki_webview::proto::{self, Hello};
use iyakki_webview::{Config, Event, Noted, View, WebView};

/// The pages open now in the full engine, per person, and the engine's name and version as the helper last said them: what the chat tool
/// `web_engine_status` reads (names and counts only, never a page).
static LIVE: Mutex<Option<Live>> = Mutex::new(None);

#[derive(Default)]
struct Live {
    pages: HashMap<String, usize>,
    engine: Option<(String, String)>,
}

fn live<T>(f: impl FnOnce(&mut Live) -> T) -> T {
    let mut g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Live::default))
}

/// What `web_engine_status` says for `user`.
pub fn status_of(user: &str) -> EngineStatus {
    let offered = crate::webengine::offered();
    EngineStatus { offered, why_not: if offered { None } else { crate::webengine::platform_note().map(str::to_string) }, pages: live(|l| l.pages.get(user).copied().unwrap_or(0)), engine: live(|l| l.engine.clone()) }
}

/// The largest picture side a spec may ask for (the shared file holds two pictures of the largest size).
const MAX_SIDE: u32 = 8192;

/// The real engine of this machine.
pub struct RealWebEngine;

fn scale_pct(s: f32) -> u32 {
    (((s * 4.0).round() / 4.0).clamp(0.5, 4.0) * 100.0).round() as u32
}

/// The helper's cookie variables for a person's two switches (F-BROW-102; the helper reads them in `setup`): always set, so what the helper
/// does never depends on the environment of the core.
pub fn session_env(p: &iyakki_shared::browsersession::Prefs) -> Vec<(String, String)> {
    let b = |v: bool| if v { "1" } else { "0" }.to_string();
    vec![("IYAKKI_WEBVIEW_KEEP_COOKIES".into(), b(p.keep_signed_in)), ("IYAKKI_WEBVIEW_KEEP_SESSION".into(), b(p.keep_signed_in && p.reopen_session))]
}

/// The tuning values of the spec that the core knows by name (a longer list, a long value or another name is dropped).
pub fn clean_tuning(t: &[(String, String)]) -> Vec<(String, String)> {
    t.iter().filter(|(k, v)| TUNING_NAMES.contains(&k.as_str()) && v.len() <= MAX_TUNING_VALUE && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))).take(MAX_TUNING).cloned().collect()
}

impl WebEngineHost for RealWebEngine {
    fn offered(&self) -> bool {
        crate::webengine::offered()
    }
    fn platform_note(&self) -> Option<String> {
        crate::webengine::platform_note().map(str::to_string)
    }
    fn allowed(&self, policy: &Policy, url: &str) -> Result<String, String> {
        crate::webengine::allowed(policy, url)
    }
    fn full_by_default(&self, host: &str) -> bool {
        crate::webengine::full_by_default(host)
    }
    fn missing_engine_banner(&self, host: &str, reader_gave_up: bool, offered: bool) -> Option<(String, String)> {
        crate::webengine::missing_engine_banner(host, reader_gave_up, offered)
    }
    fn status(&self, user: &str) -> EngineStatus {
        status_of(user)
    }
    fn died_at_start(&self, log: &[String], why: &str, ready: bool) -> bool {
        crate::webgraphics::died_at_start(log, why, ready)
    }
    fn fall_back_to_software(&self, data: &Path, user: &str, reason: &str) -> Result<Vec<GraphicsFallback>, String> {
        let profile = crate::webengine::prepare_profile(data, user)?;
        let dir = iyakki_shared::avaddon::data_of_profile(&profile).ok_or("the data folder of the profile is not known")?;
        let gpu = crate::webgraphics::gpu_id(&crate::webengine::drm_gpus());
        crate::webgraphics::fall_back_now(dir, &gpu, reason)?;
        Ok(crate::webgraphics::take_pending().into_iter().map(|p| GraphicsFallback { status: p.status, toast: p.toast, audit: p.audit }).collect())
    }
    fn start(&self, data: &Path, user: &str, spec: &EngineSpec, allow_hosts: Vec<String>) -> Result<Box<dyn View>, String> {
        let helper = crate::webengine::embedded_helper().ok_or_else(|| iyakki_shared::webengine::NOT_INSTALLED.to_string())?;
        // a site app has a profile of its own (cookies and storage never shared with the Browser tile's)
        let who = match &spec.site {
            Some(id) => iyakki_site_apps::profile_user(user, id),
            None => user.to_string(),
        };
        let profile = crate::webengine::prepare_profile(data, &who)?;
        // the content filter: a list the program handed over as data is written here, into the folder the core owns (F-SDK-1410); the variables of a
        // tab that wrote the file itself (the old, non-split path) pass as before. What happened is told in a note, never dropped.
        let mut notes = Vec::new();
        let filter_env: Vec<(String, String)> = match &spec.filter_json {
            Some(j) => match crate::webengine::apply_content_filter(&profile, Some(j)) {
                Ok(e) => {
                    notes.push(format!("Ad blocking is on: {} rules were handed to the engine.", crate::webengine::filter_rule_count(j).unwrap_or(0)));
                    e
                }
                Err(why) => {
                    notes.push(format!("Ad blocking is not applied in this page: {why}."));
                    Vec::new()
                }
            },
            None if spec.filter_env.is_empty() => {
                let _ = crate::webengine::apply_content_filter(&profile, None);
                Vec::new()
            }
            None => spec.filter_env.iter().filter(|(k, _)| k.starts_with("IYAKKI_WEBVIEW_FILTER")).cloned().collect(),
        };
        let env = crate::webengine::helper_env(&profile).map(|mut e| {
            e.extend(filter_env);
            // the person's per-site switch for graphics acceleration: a site she turned off draws on the processor
            let (pol, _) = iyakki_shared::webaccel::load(&data.join("web-profile"));
            let verdict = pol.verdict(&iyakki_shared::webengine::safe_name(&who), &spec.host);
            iyakki_shared::webaccel::apply_site_off(&mut e, &verdict);
            // the engine's share of memory and its cache model: the person's Speed and memory choice on this machine
            e.extend(clean_tuning(&spec.tuning));
            e
        });
        // the person's cookie switches (their own settings file, read here: a program cannot hand the core a different answer). When the
        // helper inherits the core's environment (no packaged helper) the whole environment is passed with the two variables added.
        let prefs = iyakki_shared::browsersession::prefs(data, user);
        let env = match env {
            Some(mut e) => {
                e.extend(session_env(&prefs));
                Some(e)
            }
            None => {
                let mut e: Vec<(String, String)> = std::env::vars().filter(|(k, _)| !k.starts_with("IYAKKI_WEBVIEW_KEEP_")).collect();
                e.extend(session_env(&prefs));
                Some(e)
            }
        };
        let (w, h) = (spec.size.0.clamp(64, MAX_SIDE), spec.size.1.clamp(64, MAX_SIDE));
        let hello = Hello {
            version: proto::VERSION,
            w,
            h,
            scale_pct: scale_pct(spec.scale),
            max_w: w.max(3840),
            max_h: h.max(2160),
            user_agent: crate::webengine::user_agent_suffix(),
            profile: profile.to_string_lossy().into_owned(),
            locale: spec.locale.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(16).collect(),
            allow_hosts,
        };
        let mut cfg = Config::new(&helper, hello);
        cfg.env = env;
        cfg.cwd = Some(profile);
        let view = WebView::start(cfg)?;
        let person = user.to_string();
        live(|l| *l.pages.entry(person.clone()).or_default() += 1);
        let noted = Noted::new(Box::new(view), notes)
            // the core owns the helper, so the core reads its sound streams for the program's sound doctor (F-SDK-1800)
            .with_sound(std::sync::Arc::new(crate::sounddoctor::CoreSound))
            .on_event(|e| {
                if let Event::Ready { engine, version } = e {
                    let (n, v) = (engine.clone(), version.clone());
                    live(|l| l.engine = Some((n, v)));
                }
            })
            .on_end(move || {
                live(|l| {
                    if let Some(n) = l.pages.get_mut(&person) {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            l.pages.remove(&person);
                        }
                    }
                })
            });
        Ok(Box::new(noted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kv(k: &str, v: &str) -> (String, String) {
        (k.to_string(), v.to_string())
    }

    #[test]
    fn only_the_two_tuning_values_the_core_knows_by_name_reach_the_helpers_environment() {
        let got = clean_tuning(&[kv("IYAKKI_WEBVIEW_MEM_MB", "1024"), kv("IYAKKI_WEBVIEW_CACHE_MODEL", "web-browser"), kv("LD_PRELOAD", "/tmp/x.so"), kv("IYAKKI_WEBVIEW_FILTER", "/etc/shadow"), kv("IYAKKI_WEBVIEW_MEM_MB", "1 2"), kv("IYAKKI_WEBVIEW_MEM_MB", &"9".repeat(65))]);
        assert_eq!(got, vec![kv("IYAKKI_WEBVIEW_MEM_MB", "1024"), kv("IYAKKI_WEBVIEW_CACHE_MODEL", "web-browser")]);
        let many: Vec<(String, String)> = (0..40).map(|_| kv("IYAKKI_WEBVIEW_MEM_MB", "1")).collect();
        assert_eq!(clean_tuning(&many).len(), iyakki_agent_api::MAX_TUNING);
    }

    #[test]
    fn the_helper_gets_the_cookie_switches_of_the_person_and_nothing_else_decides_them() {
        use iyakki_shared::browsersession::Prefs;
        let get = |p: Prefs, k: &str| session_env(&p).into_iter().find(|(n, _)| n == k).map(|(_, v)| v);
        assert_eq!(get(Prefs::default(), "IYAKKI_WEBVIEW_KEEP_COOKIES").as_deref(), Some("1"));
        assert_eq!(get(Prefs::default(), "IYAKKI_WEBVIEW_KEEP_SESSION").as_deref(), Some("1"));
        let no_session = Prefs { keep_signed_in: true, reopen_session: false };
        assert_eq!((get(no_session.clone(), "IYAKKI_WEBVIEW_KEEP_COOKIES").as_deref(), get(no_session, "IYAKKI_WEBVIEW_KEEP_SESSION").as_deref()), (Some("1"), Some("0")));
        let none = Prefs { keep_signed_in: false, reopen_session: true };
        assert_eq!((get(none.clone(), "IYAKKI_WEBVIEW_KEEP_COOKIES").as_deref(), get(none, "IYAKKI_WEBVIEW_KEEP_SESSION").as_deref()), (Some("0"), Some("0")), "no cookies means no kept session either");
    }

    #[test]
    fn the_data_calls_are_the_engines_own_functions() {
        let e = RealWebEngine;
        let p = iyakki_sec::policy::Policy::resolve(iyakki_sec::policy::Role::User, &Default::default());
        assert_eq!(e.allowed(&p, "https://a.example/x").unwrap(), "https://a.example/x");
        assert!(e.allowed(&p, "ftp://a.example/").is_err());
        assert!(e.full_by_default("www.youtube.com") && !e.full_by_default("docs.rs"));
        assert!(e.missing_engine_banner("www.youtube.com", false, false).is_some());
    }

    #[test]
    fn a_rule_list_handed_over_as_data_is_written_into_the_profile_folder_and_a_bad_one_clears_the_stale_file() {
        let d = crate::testdir::short("iyakki-cf", "write");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rules = r#"[{"trigger":{"url-filter":"ads\\.example"},"action":{"type":"block"}}]"#;
        let env = crate::webengine::apply_content_filter(&d, Some(rules)).unwrap();
        let names: Vec<&str> = env.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, vec!["IYAKKI_WEBVIEW_FILTER", "IYAKKI_WEBVIEW_FILTER_ID"]);
        assert_eq!(std::fs::read_to_string(d.join("content-filter.json")).unwrap(), rules);
        let id = std::fs::read_to_string(d.join("content-filter.id")).unwrap();
        // the same list again keeps its identifier (the engine's compiled copy is reused), a changed one gets a new one and drops the compiled copies
        std::fs::create_dir_all(d.join("content-filter-store")).unwrap();
        crate::webengine::apply_content_filter(&d, Some(rules)).unwrap();
        assert!(d.join("content-filter-store").is_dir() && std::fs::read_to_string(d.join("content-filter.id")).unwrap() == id);
        crate::webengine::apply_content_filter(&d, Some(&rules.replace("ads", "adz"))).unwrap();
        assert!(!d.join("content-filter-store").exists() && std::fs::read_to_string(d.join("content-filter.id")).unwrap() != id);
        // not a list, empty, not JSON: refused in words and the stale file is removed (a filter the person did not ask for is never left behind)
        for (bad, why) in [("{}", "not a list"), ("[]", "empty"), ("nope", "not valid")] {
            let e = crate::webengine::apply_content_filter(&d, Some(bad)).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
            assert!(!d.join("content-filter.json").exists() && !d.join("content-filter.id").exists(), "{bad}");
            crate::webengine::apply_content_filter(&d, Some(rules)).unwrap();
        }
        // no list wanted: the files go and no variable is set
        assert!(crate::webengine::apply_content_filter(&d, None).unwrap().is_empty());
        assert!(!d.join("content-filter.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_graphics_fall_back_and_the_status_are_the_cores_own_and_say_why_when_nothing_changes() {
        let e = RealWebEngine;
        // a machine with no known card: nothing changes, in words (never an Ok that did nothing)
        let d = crate::testdir::short("iyakki-cf", "fallback");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        if crate::webgraphics::gpu_id(&crate::webengine::drm_gpus()).is_empty() {
            assert!(e.fall_back_to_software(&d, "ann", "killed").unwrap_err().contains("no graphics card is known"));
        }
        assert!(e.died_at_start(&["graphics: hardware (card x)".into()], "killed by signal 11", false));
        assert!(!e.died_at_start(&[], "killed by signal 11", false));
        let st = e.status("web-status-nobody");
        assert_eq!(st.pages, 0);
        assert_eq!(st.offered, crate::webengine::offered());
        let _ = std::fs::remove_dir_all(&d);
    }
}
