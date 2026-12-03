//! The `dictation` domain of the browser tile host (F-SDK-8301): what the CHAT tile's Dictate chip asks (`available`, `start`, `stop`, `state`, `words`, the wire is written in
//! `iyakki-app-chat`'s `core_port.rs`), answered over the SDK's `DictationPort`. The host half is here and complete for everything that is not the microphone: the probe,
//! the refusals in words, the audit lines and the translation of a port's state. A browser page has NO microphone door yet (the owner parked it, D-1202-7), so a machine
//! gives the domain no port and the probe says "no": the chip is not drawn and nothing is listened to. When the microphone door exists, a `DictationPort` over it is handed to
//! [`DictationDomain::over`] and nothing else here changes. The wake phrase stays EXPERIMENTAL and is not part of this.
//! To remove: delete this file, its `mod` line, the name in `DOMAINS` and the arm in `real.rs`.

use super::tiledomain::{args, TileDomain};
use iyakki_ui_sdk::dictation::{Dictating, DictationPort};
use serde_json::{json, Value};
use std::sync::Mutex;

/// The sentence a browser page gets while it has no microphone door.
pub const NO_MICROPHONE: &str = "Dictation needs the microphone of this computer, which a page in a browser cannot use yet. Type instead, or dictate at the computer.";

/// One person's dictation domain, over a port when the machine has one.
pub struct DictationDomain(Mutex<Option<Box<dyn DictationPort + Send>>>);

impl DictationDomain {
    /// No microphone door: the probe says no and every start is refused in words.
    pub fn unavailable() -> DictationDomain {
        DictationDomain(Mutex::new(None))
    }

    /// A domain over a real port (the future microphone door).
    pub fn over(port: Box<dyn DictationPort + Send>) -> DictationDomain {
        DictationDomain(Mutex::new(Some(port)))
    }
}

impl TileDomain for DictationDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        let _ = args(json)?;
        let mut guard = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(match (method, guard.as_mut()) {
            ("available", None) => json!({ "ok": false, "error": NO_MICROPHONE }).to_string(),
            ("available", Some(_)) => json!({ "ok": true }).to_string(),
            ("start", None) => {
                audit("dictation.refused", "no microphone door");
                json!({ "ok": false, "error": NO_MICROPHONE }).to_string()
            }
            ("start", Some(p)) => match p.start() {
                Ok(()) => {
                    // the call is named, the words never are
                    audit("dictation.start", "tile");
                    json!({ "ok": true }).to_string()
                }
                Err(why) => {
                    audit("dictation.refused", "port");
                    json!({ "ok": false, "error": why }).to_string()
                }
            },
            ("stop", None) => json!({}).to_string(),
            ("stop", Some(p)) => {
                p.stop();
                audit("dictation.stop", "tile");
                json!({}).to_string()
            }
            ("state", None) => json!({ "state": "idle" }).to_string(),
            ("state", Some(p)) => match p.state() {
                Dictating::Idle => json!({ "state": "idle" }).to_string(),
                Dictating::Listening => json!({ "state": "listening" }).to_string(),
                Dictating::Failed(e) => json!({ "state": "failed", "error": e }).to_string(),
            },
            ("words", None) => json!({ "words": "" }).to_string(),
            ("words", Some(p)) => json!({ "words": p.words() }).to_string(),
            _ => return Err("unknown method".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    struct Fake {
        listening: bool,
        heard: Vec<String>,
        fail: Option<String>,
        refuse: Option<String>,
    }

    impl DictationPort for Fake {
        fn start(&mut self) -> Result<(), String> {
            if let Some(why) = &self.refuse {
                return Err(why.clone());
            }
            self.listening = true;
            Ok(())
        }
        fn stop(&mut self) {
            self.listening = false;
        }
        fn state(&mut self) -> Dictating {
            match (&self.fail, self.listening) {
                (Some(e), _) => Dictating::Failed(e.clone()),
                (None, true) => Dictating::Listening,
                (None, false) => Dictating::Idle,
            }
        }
        fn words(&mut self) -> String {
            self.heard.drain(..).collect::<Vec<_>>().join(" ")
        }
    }

    /// F-SDK-8301 (test first): with no microphone door the probe says no in words, a start is refused, nothing listens, and an unknown call is an error.
    #[test]
    fn a_browser_with_no_microphone_door_says_no_in_words_and_listens_to_nothing() {
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let d = DictationDomain::unavailable();
        let v = j(d.call("available", "{}", &audit));
        assert_eq!(v["ok"], false);
        assert!(v["error"].as_str().unwrap().contains("microphone"), "{v}");
        let s = j(d.call("start", "{}", &audit));
        assert_eq!(s["ok"], false);
        assert_eq!(s["error"], NO_MICROPHONE);
        assert_eq!(j(d.call("state", "{}", &audit))["state"], "idle");
        assert_eq!(j(d.call("words", "{}", &audit))["words"], "");
        assert_eq!(j(d.call("stop", "{}", &audit)), json!({}));
        assert!(d.call("nope", "{}", &audit).is_err());
        assert!(d.call("start", "not json", &audit).is_err());
        assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("dictation.refused")), "a refused start is one audit line: {:?}", lines.lock().unwrap());
    }

    /// F-SDK-8301 (test first): over a port the chip is offered, a start listens, the words come out once, a stop closes it, a failure and a refusal are sentences, and the audit
    /// lines name the call and never the words.
    #[test]
    fn over_a_port_the_domain_starts_listens_hands_over_the_words_once_and_stops() {
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let d = DictationDomain::over(Box::new(Fake { listening: false, heard: vec![], fail: None, refuse: None }));
        assert_eq!(j(d.call("available", "{}", &audit))["ok"], true);
        assert_eq!(j(d.call("start", "{}", &audit))["ok"], true);
        assert_eq!(j(d.call("state", "{}", &audit))["state"], "listening");
        assert_eq!(j(d.call("stop", "{}", &audit)), json!({}));
        assert_eq!(j(d.call("state", "{}", &audit))["state"], "idle");
        let said = lines.lock().unwrap().join("|");
        assert!(said.contains("dictation.start") && said.contains("dictation.stop"), "{said}");
        // a refusal of the port and a failure of the recogniser are sentences
        let r = DictationDomain::over(Box::new(Fake { listening: false, heard: vec![], fail: None, refuse: Some("Your account may not use the microphone.".into()) }));
        let v = j(r.call("start", "{}", &audit));
        assert_eq!((v["ok"].as_bool(), v["error"].as_str()), (Some(false), Some("Your account may not use the microphone.")));
        let f = DictationDomain::over(Box::new(Fake { listening: true, heard: vec!["hello world".into()], fail: Some("The recogniser stopped.".into()), refuse: None }));
        let st = j(f.call("state", "{}", &audit));
        assert_eq!((st["state"].as_str(), st["error"].as_str()), (Some("failed"), Some("The recogniser stopped.")));
        assert_eq!(j(f.call("words", "{}", &audit))["words"], "hello world");
        assert_eq!(j(f.call("words", "{}", &audit))["words"], "", "the words come out once");
        assert!(!lines.lock().unwrap().join("|").contains("hello world"), "never the words in an audit line");
    }
}
