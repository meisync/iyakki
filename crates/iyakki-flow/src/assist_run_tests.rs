//! Unit tests of the helpers of the assist run: the one-line clip of a reason and the redaction of run inputs.

use super::*;
use crate::model::Run;
use serde_json::json;

fn run_with_inputs(inputs: Value) -> Run {
    serde_json::from_value(json!({"id": "r1", "flow_id": "f", "flow": {"id": "f", "name": "F"}, "trigger": {"kind": "manual"}, "status": "failed", "inputs": inputs})).unwrap()
}

#[test]
fn clip_takes_the_first_non_blank_line_trimmed_and_cut() {
    assert_eq!(clip("\n  \n  hello world  \nnext", 5), "hello");
    assert_eq!(clip("  short  ", 40), "short");
}

#[test]
fn redaction_hides_every_input_string_of_four_or_more_characters() {
    let r = redactor_for(&run_with_inputs(json!({"token": "hunter22", "n": 3, "short": "ab"})));
    assert_eq!(r.text("the key is hunter22 and ab"), "the key is *** and ab");
}
