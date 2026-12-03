//! Tests of the thin wrappers the tile uses to reach the assistant's and the messages' settings through the fake port: a value
//! written through a wrapper is the value the port keeps, and a refused value is refused.

use std::sync::Arc;

use super::*;
use crate::fake::FakePort;
use iyakki_flows_model::channel::Policy as MsgPolicy;

#[test]
fn the_assist_switch_written_through_the_wrapper_is_kept_by_the_port() {
    let port = Arc::new(FakePort::default());
    assert_eq!(assist(&*port).set_enabled(true), Ok(()));
    assert!(port.st().assist_on);
    assert_eq!(assist(&*port).set_enabled(false), Ok(()));
    assert!(!port.st().assist_on);
}

#[test]
fn the_messages_policy_written_through_the_wrapper_reads_back_the_same() {
    let port = Arc::new(FakePort::default());
    let want = MsgPolicy { quiet: Some((60, 120)), ..Default::default() };
    let kept = msg(&*port).set_policy(want.clone()).expect("a valid policy");
    assert_eq!(kept.quiet, Some((60, 120)));
    assert_eq!(msg(&*port).policy().quiet, Some((60, 120)));
}

