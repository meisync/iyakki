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
fn redaction_hides_every_input_string_of_three_or_more_characters_and_leaves_shorter_ones_readable() {
    let r = redactor_for(&run_with_inputs(json!({"token": "hunter22", "n": 3, "short": "ab"})));
    assert_eq!(r.text("the key is hunter22 and ab"), "the key is *** and ab");
    // KI-1043 (D-FABLE-03): three characters count, as the redactor itself counts them (characters, not bytes)
    let r = redactor_for(&run_with_inputs(json!({"code": "abc", "umlauts": "äöü", "nested": {"list": ["xyz"]}})));
    assert_eq!(r.text("code abc, äöü and xyz stay out"), "code ***, *** and *** stay out");
    assert_eq!(redactor_for(&run_with_inputs(json!({"two": "ok", "one": "x"}))).text("ok x"), "ok x", "a 1 or 2 character input is not redacted: it would blur ordinary text and protects nothing");
}

#[test]
fn a_secret_input_shorter_than_three_characters_is_found_by_name_and_a_longer_or_plain_one_is_not() {
    let mut run = run_with_inputs(json!({"pin": "42", "token": "hunter22", "note": "ok", "empty": ""}));
    run.flow.inputs = ["pin", "token", "note", "empty"].map(|n| crate::model::Param { name: n.into(), ty: if n == "note" { "text".into() } else { "secret".into() }, ..Default::default() }).to_vec();
    assert_eq!(short_secret_inputs(&run), vec!["pin".to_string()], "a plain short input and an empty secret are not it");
    run.flow.inputs.clear();
    assert!(short_secret_inputs(&run).is_empty(), "no declared secret input: nothing is marked");
}
