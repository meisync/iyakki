//! Settings -> Voice, speech-to-text: which OpenAI-compatible server on THIS computer can turn speech into text, and which of its models do it.
//! A short fixed list of local ports is asked with plain GET requests (`<prefix>/models`) through a [`LocalGet`], so a fake answers in the tests and the real
//! one is the short-timeout local call of [`crate::lemonade::local_http_get`]. A model counts when its labels say `transcription` or `realtime-transcription`
//! (Lemonade), or, for a server that sends no labels, when its recipe or name says whisper. Nothing is sent but the list request; no key is read or kept.

use serde_json::Value;

/// One local port and the API prefix to try on it, with the name the person reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub port: u16,
    pub prefix: &'static str,
    pub name: &'static str,
}

/// The fixed list, in the order they are asked. A port that answers on the first prefix is not asked on the second.
pub const PROBES: [Probe; 5] = [
    Probe { port: 13305, prefix: "/api/v1", name: "Lemonade" },
    Probe { port: 8000, prefix: "/api/v1", name: "Lemonade (older port)" },
    Probe { port: 8000, prefix: "/v1", name: "Server on port 8000" },
    Probe { port: 8080, prefix: "/v1", name: "Server on port 8080" },
    Probe { port: 11434, prefix: "/v1", name: "Ollama" },
];

/// `GET path` on a port of this computer: (status, body), or `None` when nothing answers.
pub trait LocalGet {
    fn get(&self, port: u16, path: &str) -> Option<(u16, String)>;
}

/// A local server that answered, and its speech-to-text models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SttServer {
    pub name: String,
    /// `http://127.0.0.1:13305/api/v1`
    pub base: String,
    pub models: Vec<String>,
}

impl SttServer {
    /// The address the transcription call goes to.
    pub fn url(&self) -> String {
        format!("{}/audio/transcriptions", self.base)
    }
}

fn is_stt(m: &Value) -> bool {
    let has = |l: &str| m.get("labels").and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x.as_str().is_some_and(|s| s.eq_ignore_ascii_case(l))));
    if m.get("labels").is_some_and(Value::is_array) {
        return has("transcription") || has("realtime-transcription");
    }
    let recipe = m.get("recipe").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let id = m.get("id").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    recipe == "whispercpp" || id.contains("whisper")
}

/// Ask every port of [`PROBES`] and return the servers that answer with a model list, each with its speech-to-text models (possibly none).
pub fn detect(g: &dyn LocalGet) -> Vec<SttServer> {
    let mut out: Vec<SttServer> = Vec::new();
    for p in PROBES {
        if out.iter().any(|s| s.base.contains(&format!(":{}/", p.port))) {
            continue;
        }
        let Some((200, body)) = g.get(p.port, &format!("{}/models", p.prefix)) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(body.trim()) else { continue };
        let Some(list) = v.get("data").and_then(Value::as_array) else { continue };
        let models = list.iter().filter(|m| m.get("downloaded").and_then(Value::as_bool).unwrap_or(true) && is_stt(m)).filter_map(|m| m.get("id").and_then(Value::as_str)).filter(|id| crate::providers::valid_model_name(id)).map(str::to_string).collect();
        out.push(SttServer { name: p.name.into(), base: format!("http://127.0.0.1:{}{}", p.port, p.prefix), models });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up computer: the answers by (port, path); every other call finds nothing.
    struct Fake(Vec<(u16, &'static str, u16, String)>, std::sync::Mutex<Vec<(u16, String)>>);
    impl Fake {
        fn new(a: Vec<(u16, &'static str, u16, &str)>) -> Fake {
            Fake(a.into_iter().map(|(p, s, c, b)| (p, s, c, b.to_string())).collect(), Default::default())
        }
    }
    impl LocalGet for Fake {
        fn get(&self, port: u16, path: &str) -> Option<(u16, String)> {
            self.1.lock().unwrap().push((port, path.to_string()));
            self.0.iter().find(|(p, s, _, _)| *p == port && *s == path).map(|(_, _, c, b)| (*c, b.clone()))
        }
    }

    const LEMONADE: &str = r#"{"object":"list","data":[{"id":"Qwen3-0.6B-GGUF","labels":["reasoning"]},{"id":"Whisper-Tiny","labels":["transcription","realtime-transcription"]},{"id":"Whisper-Base","labels":["transcription"],"downloaded":false},{"id":"kokoro-v1","labels":["tts"]}]}"#;

    #[test]
    fn a_lemonade_on_13305_gives_its_downloaded_transcription_models_and_the_api_prefix() {
        let f = Fake::new(vec![(13305, "/api/v1/models", 200, LEMONADE)]);
        let s = detect(&f);
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!((s[0].name.as_str(), s[0].base.as_str()), ("Lemonade", "http://127.0.0.1:13305/api/v1"));
        assert_eq!(s[0].models, vec!["Whisper-Tiny".to_string()]);
        assert_eq!(s[0].url(), "http://127.0.0.1:13305/api/v1/audio/transcriptions");
    }

    #[test]
    fn nothing_answering_gives_an_empty_list_and_every_fixed_port_was_asked_once() {
        let f = Fake::new(vec![]);
        assert!(detect(&f).is_empty());
        let asked = f.1.lock().unwrap().clone();
        let ports: Vec<u16> = asked.iter().map(|a| a.0).collect();
        assert_eq!(ports, vec![13305, 8000, 8000, 8080, 11434]);
        assert!(asked.iter().all(|a| a.1.ends_with("/models")), "only the list is asked: {asked:?}");
    }

    #[test]
    fn a_server_without_labels_counts_whisper_models_and_the_v1_prefix_is_kept() {
        let f = Fake::new(vec![(8080, "/v1/models", 200, r#"{"data":[{"id":"whisper-large-v3"},{"id":"llama-3"}]}"#), (11434, "/v1/models", 200, r#"{"data":[{"id":"qwen3:8b"}]}"#)]);
        let s = detect(&f);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].base.as_str(), s[0].models.clone()), ("http://127.0.0.1:8080/v1", vec!["whisper-large-v3".to_string()]));
        assert_eq!((s[1].name.as_str(), s[1].models.len()), ("Ollama", 0), "a server with no speech model is still listed, with none");
    }

    #[test]
    fn port_8000_on_the_api_prefix_is_not_asked_again_on_v1_and_bad_answers_are_skipped() {
        let f = Fake::new(vec![(8000, "/api/v1/models", 200, LEMONADE), (8080, "/v1/models", 200, "<html>"), (11434, "/v1/models", 401, "{}")]);
        let s = detect(&f);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].name, "Lemonade (older port)");
        assert!(!f.1.lock().unwrap().iter().any(|a| a.0 == 8000 && a.1 == "/v1/models"));
    }
}

/// The real [`LocalGet`]: the short-timeout call of this computer's own loopback.
pub struct Loopback;

impl LocalGet for Loopback {
    fn get(&self, port: u16, path: &str) -> Option<(u16, String)> {
        crate::lemonade::local_http_get(port, path)
    }
}

#[cfg(test)]
mod loopback_tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn the_loopback_get_reads_a_real_answer_on_this_computer_and_finds_nothing_on_a_closed_port() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = [0u8; 512];
            let n = c.read(&mut buf).unwrap();
            let asked = String::from_utf8_lossy(&buf[..n]).to_string();
            c.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"data\":[]}").unwrap();
            asked
        });
        let got = Loopback.get(port, "/api/v1/models");
        assert_eq!(got, Some((200, "{\"data\":[]}".to_string())));
        assert!(t.join().unwrap().starts_with("GET /api/v1/models HTTP/1.0"));
        assert_eq!(Loopback.get(port, "/x"), None, "the listener is gone");
    }
}
