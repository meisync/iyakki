//! Unit tests of the engine's input binding: defaults fill in, a given value wins, and a missing required input is named.

use super::*;
use crate::model::Param;
use serde_json::json;

fn flow_with_inputs() -> Flow {
    let mut f = Flow::new("f", "F");
    f.inputs = vec![Param { name: "a".into(), required: true, ..Default::default() }, Param { name: "b".into(), default: Some(json!(2)), ..Default::default() }];
    f
}

#[test]
fn bind_inputs_fills_a_missing_input_from_its_default() {
    let got = bind_inputs(&flow_with_inputs(), &json!({"a": 1})).unwrap();
    assert_eq!(got, json!({"a": 1, "b": 2}));
}

#[test]
fn bind_inputs_names_the_missing_required_input() {
    assert_eq!(bind_inputs(&flow_with_inputs(), &json!({"b": 3})), Err("the flow needs an input `a`".to_string()));
}
