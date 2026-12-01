//! The `tales` domain of the browser tile host (F-SDK-1103): what the TALES tile (`iyakki-app-tales`, the wire is `iyakki_sdk_tile::tales`) asks of the core, answered
//! over the SDK's `TalesPort`: the person's story library, the writing model, reading aloud, pictures and the saved sound.
//!
//! There is no real port for this domain yet: the shell's is `CoreTalesPort` in `iyakki-apps` (over the story store, the speech engines, the sound output and the
//! picture backends), and the agent's tile host cannot use that crate. A machine without a real port refuses each call in words (F-SDK-6001); the domain, its tile and
//! its wire are done and run over the SDK's made-up port.

use super::tiledomain::{lock, TileDomain};
use iyakki_ui_sdk::tales::TalesPort;
use std::sync::Mutex;

/// Run one call of the tile on a port; the text is the JSON `CoreTales` decodes (`{"error": sentence}` is a refusal of the port).
pub fn call_on(port: &mut dyn TalesPort, method: &str, json: &str) -> Result<String, String> {
    iyakki_sdk_tile::tales::serve(port, method, json)
}

/// One person's TALES domain over a port.
pub struct TalesDomain(Mutex<Box<dyn TalesPort + Send>>);

impl TalesDomain {
    pub fn new(port: Box<dyn TalesPort + Send>) -> TalesDomain {
        TalesDomain(Mutex::new(port))
    }
}

impl TileDomain for TalesDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::tales::MemTales;
    use serde_json::Value;
    use crate::webservice::tiledomain::scripted::MemDomain;

    #[test]
    fn a_domain_over_a_made_up_port_lists_the_library_and_says_a_refusal_in_words_and_an_unknown_method_is_an_error() {
        let d = MemDomain::new(MemTales::demo, |p: &mut MemTales, _a, m, j| call_on(p, m, j));
        let audit = |_: &str, _: &str| {};
        let v: Value = serde_json::from_str(&d.call("library", "{}", &audit).unwrap()).unwrap();
        assert!(!v["stories"].as_array().unwrap().is_empty());
        let r: Value = serde_json::from_str(&d.call("open", r#"{"id":"zz"}"#, &audit).unwrap()).unwrap();
        assert!(r["error"].is_string());
        assert!(d.call("nope", "{}", &audit).is_err());
        assert!(d.call("library", "not json", &audit).is_err());
    }
}
