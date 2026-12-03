//! Unit tests for the scope table of the FLOWS calls over the socket (which scope each call needs, and the sentence for a refusal).

use super::*;

#[test]
fn reading_flows_needs_the_read_scope() {
    assert_eq!(flows_scope("FlowsRuns", "get_run"), Some("flows:read"));
    assert_eq!(flows_scope("ServicesHandle", "flows_jobs"), Some("flows:read"));
    assert_eq!(flows_scope("FlowsMeta", "user"), Some("flows:read"));
}

#[test]
fn changing_flows_needs_the_edit_scope() {
    assert_eq!(flows_scope("FlowsDrafts", "publish"), Some(FLOWS_EDIT));
    assert_eq!(flows_scope("FlowsChannel", "chan_set"), Some("flows:edit"));
}

#[test]
fn running_and_hooks_have_their_own_scopes() {
    assert_eq!(flows_scope("FlowsRuns", "start_run"), Some("flows:run"));
    assert_eq!(flows_scope("FlowsDrafts", "allow_program"), Some(FLOWS_HOOKS));
    assert_eq!(flows_scope("FlowsHooks", "hook_create"), Some("flows:hooks"));
}

#[test]
fn a_method_the_table_does_not_name_needs_a_scope_nobody_holds() {
    assert_eq!(flows_scope("FlowsMeta", "not_a_call"), Some("flows:unknown-call"));
}

#[test]
fn calls_outside_the_flows_objects_are_not_judged_here() {
    assert_eq!(flows_scope("ServicesHandle", "other"), None);
    assert_eq!(flows_scope("PlatformApi", "start_run"), None);
}

#[test]
fn the_refusal_names_the_call_and_the_scope() {
    assert_eq!(refused("FlowsRuns", "start_run", "flows:run"), "not served over the UI socket: FlowsRuns::start_run needs the scope flows:run, which this socket does not hold");
}
