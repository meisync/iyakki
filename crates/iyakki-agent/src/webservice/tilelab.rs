//! The `lab` domain of the browser tile host (F-SDK-1064): what the LAB tile (`iyakki-app-lab`, the wire is `iyakki_sdk_tile::lab`) asks of the core, answered over the
//! SDK's `LabPort`: the model lists, a picture or a vision job, the video questions, the log and the copy.
//!
//! There is no real port for this domain yet: the shell's is `CoreLabPort` in `iyakki-apps` (over the picture and vision backends, the camera, the screen and the person's
//! file rules), and the agent's tile host cannot use that crate. A machine without a real port refuses each call in words (F-SDK-6002); the domain, its tile and its wire
//! are done and run over the SDK's made-up port.

use super::tiledomain::{lock, TileDomain};
use iyakki_ui_sdk::lab::LabPort;
use std::sync::Mutex;

/// Run one call of the tile on a port; the text is the JSON `CoreLab` decodes (`{"error": sentence}` is a refusal of the port).
pub fn call_on(port: &mut dyn LabPort, method: &str, json: &str) -> Result<String, String> {
    iyakki_sdk_tile::lab::serve(port, method, json)
}

/// One person's LAB domain over a port.
pub struct LabDomain(Mutex<Box<dyn LabPort + Send>>);

impl LabDomain {
    pub fn new(port: Box<dyn LabPort + Send>) -> LabDomain {
        LabDomain(Mutex::new(port))
    }
}

impl TileDomain for LabDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webservice::tiledomain::scripted::MemDomain;
    use iyakki_ui_sdk::lab::MemLab;
    use serde_json::Value;

    #[test]
    fn a_domain_over_a_made_up_port_lists_the_models_and_makes_a_picture_and_says_a_refusal_in_words_and_an_unknown_method_is_an_error() {
        let d = MemDomain::new(MemLab::demo, |p: &mut MemLab, _a, m, j| call_on(p, m, j));
        let audit = |_: &str, _: &str| {};
        let c: Value = serde_json::from_str(&d.call("catalogue", "{}", &audit).unwrap()).unwrap();
        assert_eq!(c["pictures"].as_array().unwrap().len(), 2);
        let model = c["pictures"][0].clone();
        let job = serde_json::json!({"job": {"kind": "picture", "request": {"provider": model["provider"], "model": model["model"], "prompt": "a fox", "negative": null, "width": 64, "height": 48, "steps": null, "seed": 3}}});
        assert_eq!(d.call("start", &job.to_string(), &audit).unwrap(), "{}");
        let again: Value = serde_json::from_str(&d.call("start", &job.to_string(), &audit).unwrap()).unwrap();
        assert!(again["error"].as_str().unwrap().contains("running already"), "{again}");
        let done: Value = serde_json::from_str(&d.call("poll", "{}", &audit).unwrap()).unwrap();
        assert_eq!(done["state"], "picture");
        assert!(done["picture"]["view"]["data"].as_str().unwrap().len() > 100, "the bytes travel in base64");
        assert!(d.call("nope", "{}", &audit).is_err());
        assert!(d.call("log", "not json", &audit).is_err());
    }
}
