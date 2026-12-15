//! The `flows` domain of the browser tile host (F-SDK-3010): what the FLOWS tile (`iyakki-app-flows`, the wire is `iyakki_sdk_tile::flows`) asks of the core, answered over
//! the SDK's `FlowsPort`. The real port is `iyakki_flows_sdkport::port::CoreFlowsPort` over the person's flows jobs (the same engine, store and audit as the shell's FLOWS
//! screen and the chat's flow tools), made by [`super::deps::Extras::tile_domain`] with the person's policy, so what the policy does not allow is refused in words by the
//! jobs themselves. The conversions of runs, steps, drafts and versions are the shared crate's, not a copy: the shell and the browser read an engine the same way.

use super::tiledomain::{lock, TileDomain};
use iyakki_ui_sdk::flows::FlowsPort;
use std::sync::Mutex;

/// Run one call of the tile on a port; the text is the JSON `CoreFlows` decodes (`{"error": sentence}` is a refusal of the port).
pub fn call_on(port: &mut dyn FlowsPort, method: &str, json: &str) -> Result<String, String> {
    iyakki_sdk_tile::flows::serve(port, method, json)
}

/// One person's FLOWS domain over a port.
pub struct FlowsDomain(Mutex<Box<dyn FlowsPort + Send>>);

impl FlowsDomain {
    pub fn new(port: Box<dyn FlowsPort + Send>) -> FlowsDomain {
        FlowsDomain(Mutex::new(port))
    }
}

impl TileDomain for FlowsDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        // the port writes its own `flows.tile.*` audit lines through the jobs
        call_on(&mut **lock(&self.0), method, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webservice::tiledomain::scripted::MemDomain;
    use iyakki_ui_sdk::flows::MemFlows;
    use serde_json::Value;

    #[test]
    fn a_domain_over_a_made_up_port_answers_the_wire_and_says_a_refusal_in_words_and_an_unknown_method_is_an_error() {
        // a made-up port is not `Send`: it lives on a thread of its own, as in the tile tests
        let d = MemDomain::new(MemFlows::demo, |p: &mut MemFlows, _a, m, j| call_on(p, m, j));
        let audit = |_: &str, _: &str| {};
        let v: Value = serde_json::from_str(&d.call("flows", "{}", &audit).unwrap()).unwrap();
        assert_eq!(v["flows"].as_array().unwrap().len(), 2);
        let r: Value = serde_json::from_str(&d.call("run", r#"{"id":"zz"}"#, &audit).unwrap()).unwrap();
        assert_eq!(r["error"], "no such run");
        assert!(d.call("nope", "{}", &audit).is_err());
        assert!(d.call("flows", "not json", &audit).is_err());
    }
}
