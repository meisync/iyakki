//! The tiny HTTP reader and writer live in `iyakki_agent::httpmini` (shared with the voice helper); re-exported here.
pub use iyakki_agent::httpmini::*;

/// A request body read as JSON at a network door (KI-6077): text nested too deeply is refused with one plain sentence and an audit line
/// before anything parses it; anything else that is not JSON is the usual "bad request".
pub fn json_body(door: &str, body: &[u8]) -> Result<serde_json::Value, Response> {
    iyakki_sec::jsondepth::parse_value(door, body).map_err(|e| Response::error(400, if e == iyakki_sec::jsondepth::REFUSED_SENTENCE { iyakki_sec::jsondepth::REFUSED_SENTENCE } else { "bad request" }))
}
