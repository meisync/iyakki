//! Unit tests of the camera node: who counts as attended, which steps show a picture to a model, and the settings check.

use super::*;
use crate::kinds::Registry;
use crate::model::{Flow, Node};
use serde_json::json;

fn msgs(cfg: Value, allowed: bool) -> Vec<String> {
    let mut flow = Flow::new("f", "F");
    flow.defaults.camera.allowed = allowed;
    let reg = Registry::builtin();
    let k = reg.get("cam_photo").unwrap();
    k.validate(&Node::new("n", "cam_photo", cfg), &flow).into_iter().map(|i| i.msg).collect()
}

#[test]
fn runs_started_by_hand_or_from_chat_are_attended() {
    assert!(run_is_attended(&json!({"run": {"trigger": "manual"}})));
    assert!(run_is_attended(&json!({"run": {"trigger": "chat"}})));
    assert!(run_is_attended(&json!({"run": {"trigger": ""}})));
    assert!(run_is_attended(&Value::Null));
}

#[test]
fn a_camera_step_warns_while_the_flow_is_not_allowed_the_camera() {
    let m = msgs(json!({}), false);
    assert_eq!(m.len(), 1);
    assert!(m[0].starts_with("the camera is not allowed for this flow yet"), "got {}", m[0]);
}

#[test]
fn keep_is_on_or_off_unless_it_is_a_template() {
    assert_eq!(msgs(json!({"keep": "yes"}), true), vec!["keep is on or off"]);
    assert!(msgs(json!({"keep": "{{flag}}"}), true).is_empty());
}

#[test]
fn a_camera_name_may_not_hold_a_control_character_or_be_over_120_characters() {
    assert_eq!(msgs(json!({"device": "usb\n0"}), true), vec!["the camera name is not usable"]);
    assert_eq!(msgs(json!({"device": "c".repeat(121)}), true), vec!["the camera name is not usable"]);
    assert!(msgs(json!({"device": "c".repeat(120)}), true).is_empty());
}
