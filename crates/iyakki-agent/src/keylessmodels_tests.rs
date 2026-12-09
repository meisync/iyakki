//! The keyless "try it" services (lane K): consent first, limits said in words, audit without content. A fake transport only: no test here
//! touches the internet (the real calls are Manual `needed`, see docs/development/KEYLESS-MODELS.md).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_proxy::{Upstream, UpstreamResponse};

use crate::chat::Message;
use crate::keylessmodels::*;

type Call = (String, String, Vec<(String, String)>, String);

/// A transport that records every request and answers from a closure (method, url) -> (status, body).
struct Fake {
    calls: Mutex<Vec<Call>>,
    reply: Mutex<Box<dyn Fn(&str, &str) -> (u16, String) + Send + Sync>>,
}
impl Upstream for Fake {
    fn request(&self, m: &str, url: &str, h: &[(String, String)], b: &[u8]) -> Result<UpstreamResponse, String> {
        self.calls.lock().unwrap().push((m.into(), url.into(), h.to_vec(), String::from_utf8_lossy(b).into()));
        let (status, body) = (self.reply.lock().unwrap())(m, url);
        Ok(UpstreamResponse { status, body: body.into_bytes() })
    }
}

struct Rig {
    kl: Keyless,
    fake: Arc<Fake>,
    audit: Arc<Mutex<Vec<String>>>,
    clock: Arc<AtomicU64>,
    dir: std::path::PathBuf,
}

const KILO_LIST: &str = r#"{"data":[{"id":"kilo-auto/efficient"},{"id":"recursive/flint-v1.1:free"},{"id":"openai/gpt-5"},{"id":"nvidia/nemotron-3.5-lightning:free"}]}"#;
const OVH_LIST: &str = r#"{"object":"list","data":[{"id":"whisper-large-v3"},{"id":"nvr-tts-en-us"},{"id":"gpt-oss-20b"},{"id":"bge-m3"},{"id":"Qwen3-Embedding-8B"},{"id":"stable-diffusion-xl-base-v10"},{"id":"Qwen3Guard-Gen-8B"},{"id":"Olala-v1.0-translate"},{"id":"Meta-Llama-3_3-70B-Instruct"}]}"#;
const ANSWER: &str = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"SECRET-ANSWER"},"finish_reason":"stop"}]}"#;

fn rig() -> Rig {
    let dir = std::env::temp_dir().join(format!("iyakki-keyless-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    rig_in(dir)
}

fn rig_in(dir: std::path::PathBuf) -> Rig {
    let fake = Arc::new(Fake {
        calls: Mutex::new(Vec::new()),
        reply: Mutex::new(Box::new(|m, url| match (m, url) {
            ("GET", u) if u.starts_with("https://ai-gateway.kilo.ai/") => (200, KILO_LIST.into()),
            ("GET", _) => (200, OVH_LIST.into()),
            _ => (200, ANSWER.into()),
        })),
    });
    let audit = Arc::new(Mutex::new(Vec::new()));
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let (a, c) = (audit.clone(), clock.clone());
    let kl = Keyless::new(&dir, fake.clone(), Arc::new(move |_p: &str, l: &str| a.lock().unwrap().push(l.to_string())), Arc::new(move || c.load(Ordering::SeqCst)));
    Rig { kl, fake, audit, clock, dir }
}

impl Rig {
    fn calls(&self) -> usize {
        self.fake.calls.lock().unwrap().len()
    }
    fn say(&self, s: &str, model: &str) -> Result<String, String> {
        self.kl.backend("alice", s, model)?.complete(&[Message::user("SECRET-PROMPT-123")])
    }
    fn reply(&self, f: impl Fn(&str, &str) -> (u16, String) + Send + Sync + 'static) {
        *self.fake.reply.lock().unwrap() = Box::new(f);
    }
}

#[test]
fn nothing_is_sent_before_the_person_agrees_and_a_no_stores_nothing() {
    let r = rig();
    assert!(r.kl.models("alice", "kilo").unwrap_err().contains("agree"));
    assert!(r.say("kilo", "recursive/flint-v1.1:free").is_err());
    assert!(r.kl.enable("alice", "kilo", false).unwrap_err().contains("agree"));
    assert!(!r.kl.is_on("alice", "kilo"));
    assert_eq!(r.calls(), 0, "no request of any kind before a yes");
    assert!(r.kl.enable("alice", "nowhere", true).is_err());
}

#[test]
fn the_consent_card_says_in_words_what_leaves_and_the_verified_limits() {
    let r = rig();
    let kilo = r.kl.consent_card("kilo").unwrap();
    for w in ["leave this computer", "Kilo", "no account", "same IP address", "200 requests an hour", "log", "train", "secrets", "personal data", "tell you", "withdraw"] {
        assert!(kilo.contains(w), "kilo card lacks {w:?}: {kilo}");
    }
    let ovh = r.kl.consent_card("ovh").unwrap();
    for w in ["leave this computer", "OVHcloud", "2 requests a minute", "each model", "same IP address", "secrets"] {
        assert!(ovh.contains(w), "ovh card lacks {w:?}: {ovh}");
    }
    assert!(r.kl.consent_card("nowhere").is_err());
    assert_eq!(r.calls(), 0);
}

#[test]
fn the_kilo_list_keeps_only_free_models_and_is_asked_without_any_key() {
    let r = rig();
    r.kl.enable("alice", "kilo", true).unwrap();
    let m = r.kl.models("alice", "kilo").unwrap();
    assert_eq!(m, vec!["nvidia/nemotron-3.5-lightning:free".to_string(), "recursive/flint-v1.1:free".to_string()]);
    let calls = r.fake.calls.lock().unwrap();
    assert_eq!((calls[0].0.as_str(), calls[0].1.as_str()), ("GET", "https://ai-gateway.kilo.ai/api/v1/models"));
    assert!(calls[0].2.iter().all(|(k, _)| !k.eq_ignore_ascii_case("authorization") && !k.to_lowercase().contains("key")), "no key header");
}

#[test]
fn the_ovh_list_drops_speech_embedding_picture_and_guard_models() {
    let r = rig();
    r.kl.enable("alice", "ovh", true).unwrap();
    let m = r.kl.models("alice", "ovh").unwrap();
    assert_eq!(m, vec!["Meta-Llama-3_3-70B-Instruct".to_string(), "gpt-oss-20b".to_string()]);
    assert_eq!(r.fake.calls.lock().unwrap()[0].1, "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/models");
}

#[test]
fn a_chat_goes_to_the_service_and_the_audit_line_names_service_and_model_only() {
    let r = rig();
    r.kl.enable("alice", "kilo", true).unwrap();
    let a = r.say("kilo", "recursive/flint-v1.1:free").unwrap();
    assert_eq!(a, "SECRET-ANSWER");
    {
        let calls = r.fake.calls.lock().unwrap();
        assert_eq!(calls[0].1, "https://ai-gateway.kilo.ai/api/v1/chat/completions");
        assert!(calls[0].3.contains("SECRET-PROMPT-123"), "the prompt is what is sent (after the yes)");
    }
    let lines = r.audit.lock().unwrap().clone();
    assert!(lines.iter().any(|l| l == "keyless.use kilo recursive/flint-v1.1:free"), "{lines:?}");
    assert!(lines.iter().any(|l| l == "keyless.enable kilo"), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("SECRET")), "never the content: {lines:?}");
}

#[test]
fn kilo_refuses_a_model_that_is_not_free_before_anything_is_sent() {
    let r = rig();
    r.kl.enable("alice", "kilo", true).unwrap();
    let e = r.say("kilo", "openai/gpt-5").unwrap_err();
    assert!(e.contains("free"), "{e}");
    assert_eq!(r.calls(), 0);
}

#[test]
fn a_429_is_said_in_words_with_when_to_retry_and_the_next_try_waits_without_sending() {
    let r = rig();
    r.kl.enable("alice", "ovh", true).unwrap();
    r.reply(|_, _| (429, r#"{"error":{"message":"rate limit"}}"#.into()));
    let e = r.say("ovh", "gpt-oss-20b").unwrap_err();
    assert!(e.contains("OVHcloud") && e.contains("too many requests") && e.contains("try again in"), "{e}");
    assert!(e.contains("another service") || e.contains("nothing was switched"), "says it did not fall back: {e}");
    assert_eq!(r.calls(), 1);
    // inside the cool-down: refused client-side, nothing sent
    r.clock.fetch_add(5_000, Ordering::SeqCst);
    let e2 = r.say("ovh", "gpt-oss-20b").unwrap_err();
    assert!(e2.contains("try again in"), "{e2}");
    assert_eq!(r.calls(), 1, "no retry storm");
    // after the wait it sends again
    r.reply(|_, _| (200, ANSWER.into()));
    r.clock.fetch_add(61_000, Ordering::SeqCst);
    assert_eq!(r.say("ovh", "gpt-oss-20b").unwrap(), "SECRET-ANSWER");
    assert_eq!(r.calls(), 2);
}

#[test]
fn ovh_allows_two_a_minute_for_each_model_and_the_third_is_refused_before_sending() {
    let r = rig();
    r.kl.enable("alice", "ovh", true).unwrap();
    r.say("ovh", "gpt-oss-20b").unwrap();
    r.say("ovh", "gpt-oss-20b").unwrap();
    let e = r.say("ovh", "gpt-oss-20b").unwrap_err();
    assert!(e.contains("2 requests a minute") && e.contains("try again in"), "{e}");
    assert_eq!(r.calls(), 2);
    r.say("ovh", "Meta-Llama-3_3-70B-Instruct").unwrap();
    assert_eq!(r.calls(), 3, "another model has its own window");
    r.clock.fetch_add(61_000, Ordering::SeqCst);
    r.say("ovh", "gpt-oss-20b").unwrap();
    assert_eq!(r.calls(), 4);
}

#[test]
fn kilo_allows_two_hundred_an_hour_for_the_whole_service() {
    let r = rig();
    r.kl.enable("alice", "kilo", true).unwrap();
    for i in 0..200 {
        r.clock.fetch_add(1_000, Ordering::SeqCst);
        r.say("kilo", "recursive/flint-v1.1:free").unwrap_or_else(|e| panic!("call {i}: {e}"));
    }
    let e = r.say("kilo", "nvidia/nemotron-3.5-lightning:free").unwrap_err();
    assert!(e.contains("200 requests an hour") && e.contains("try again in"), "{e}");
    assert_eq!(r.calls(), 200);
}

#[test]
fn withdrawing_the_consent_stops_use_at_once_and_clears_the_choice() {
    let r = rig();
    r.kl.enable("alice", "kilo", true).unwrap();
    r.kl.choose("alice", "kilo", "recursive/flint-v1.1:free").unwrap();
    assert_eq!(r.kl.chosen("alice"), Some(("kilo".into(), "recursive/flint-v1.1:free".into())));
    let backend = r.kl.backend("alice", "kilo", "recursive/flint-v1.1:free").unwrap();
    backend.complete(&[Message::user("hi")]).unwrap();
    r.kl.disable("alice", "kilo").unwrap();
    let n = r.calls();
    assert!(backend.complete(&[Message::user("hi")]).unwrap_err().contains("agree"), "a backend made before the withdrawal stops too");
    assert!(r.kl.models("alice", "kilo").is_err());
    assert_eq!(r.calls(), n);
    assert_eq!(r.kl.chosen("alice"), None);
    assert!(r.audit.lock().unwrap().iter().any(|l| l == "keyless.disable kilo"));
}

#[test]
fn consent_is_per_person_and_kept_across_a_restart() {
    let r = rig();
    r.kl.enable("alice", "kilo", true).unwrap();
    assert!(r.kl.models("bob", "kilo").unwrap_err().contains("agree"), "another person's yes does not count");
    assert!(r.say("kilo", "recursive/flint-v1.1:free").is_ok());
    assert!(r.kl.backend("bob", "kilo", "recursive/flint-v1.1:free").is_err(), "no backend for a person who did not agree");
    let again = rig_in(r.dir.clone());
    assert!(again.kl.is_on("alice", "kilo") && !again.kl.is_on("bob", "kilo") && !again.kl.is_on("alice", "ovh"));
    let st = again.kl.status("alice");
    assert_eq!(st.iter().map(|s| (s.id.as_str(), s.on)).collect::<Vec<_>>(), vec![("kilo", true), ("ovh", false)]);
}

#[test]
fn choosing_needs_the_yes_and_a_valid_model_and_is_audited_by_name_only() {
    let r = rig();
    assert!(r.kl.choose("alice", "kilo", "recursive/flint-v1.1:free").unwrap_err().contains("agree"));
    r.kl.enable("alice", "kilo", true).unwrap();
    assert!(r.kl.choose("alice", "kilo", "openai/gpt-5").is_err(), "not a free model");
    assert!(r.kl.choose("alice", "kilo", "bad model; rm").is_err());
    r.kl.choose("alice", "kilo", "recursive/flint-v1.1:free").unwrap();
    assert_eq!(r.kl.chosen("bob"), None);
    assert!(r.audit.lock().unwrap().iter().any(|l| l == "keyless.choose kilo recursive/flint-v1.1:free"));
}

#[test]
fn a_network_error_is_said_in_words_and_nothing_else_is_tried() {
    struct Down;
    impl Upstream for Down {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
            Err("connection refused".into())
        }
    }
    let dir = std::env::temp_dir().join(format!("iyakki-keyless-down-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let kl = Keyless::new(&dir, Arc::new(Down), Arc::new(|_, _| {}), Arc::new(|| 5));
    kl.enable("alice", "kilo", true).unwrap();
    let e = kl.backend("alice", "kilo", "recursive/flint-v1.1:free").unwrap().complete(&[Message::user("hi")]).unwrap_err();
    assert!(e.contains("Kilo") && e.contains("could not be reached") && e.contains("nothing was sent to another service"), "{e}");
}

#[test]
fn the_limit_left_is_said_from_the_services_own_window_and_counts_back_up_when_the_hour_passes() {
    let r = rig();
    r.kl.enable("alice", "kilo", true).unwrap();
    assert_eq!(r.kl.left("kilo"), Some(200));
    assert_eq!(r.kl.left_words("kilo"), "200 of 200 requests left this hour");
    for _ in 0..3 {
        r.clock.fetch_add(1_000, Ordering::SeqCst);
        r.say("kilo", "recursive/flint-v1.1:free").unwrap();
    }
    assert_eq!(r.kl.left("kilo"), Some(197));
    assert_eq!(r.kl.left_words("kilo"), "197 of 200 requests left this hour");
    // the window is the service's own: it does not move with the person, and an hour later the requests have left it
    r.clock.fetch_add(3_600_000, Ordering::SeqCst);
    assert_eq!(r.kl.left_words("kilo"), "200 of 200 requests left this hour");
}

#[test]
fn a_limit_counted_for_each_model_says_so_in_words_and_an_unknown_service_says_nothing() {
    let r = rig();
    r.kl.enable("alice", "ovh", true).unwrap();
    r.say("ovh", "gpt-oss-20b").unwrap();
    assert_eq!(r.kl.left("ovh"), None, "what is left depends on the model");
    assert_eq!(r.kl.left_words("ovh"), "2 requests a minute for each model");
    assert_eq!(r.kl.left("nowhere"), None);
    assert_eq!(r.kl.left_words("nowhere"), "");
}

#[test]
fn the_listed_models_are_read_without_the_network_only_while_the_person_agreed() {
    let r = rig();
    assert!(r.kl.listed("alice", "kilo").is_empty(), "nothing listed before the first list");
    r.kl.enable("alice", "kilo", true).unwrap();
    assert!(r.kl.listed("alice", "kilo").is_empty(), "agreeing alone lists nothing");
    r.kl.models("alice", "kilo").unwrap();
    let n = r.calls();
    assert_eq!(r.kl.listed("alice", "kilo"), vec!["nvidia/nemotron-3.5-lightning:free".to_string(), "recursive/flint-v1.1:free".to_string()]);
    assert_eq!(r.calls(), n, "reading the held list sends nothing");
    assert!(r.kl.listed("bob", "kilo").is_empty(), "another person's agreement is not this person's list");
    r.kl.disable("alice", "kilo").unwrap();
    assert!(r.kl.listed("alice", "kilo").is_empty(), "withdrawn: nothing is shown");
}
