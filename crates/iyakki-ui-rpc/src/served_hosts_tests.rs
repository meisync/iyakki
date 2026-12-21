//! Unit tests for the `kubectl` read allow-list of the dashboards and the base64 reader of the byte calls.

use super::*;

fn argv(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn a_read_verb_with_ordinary_flags_is_allowed() {
    assert_eq!(kubectl_allowed(&argv(&["get", "pods", "-n", "x"])), Ok(()));
    assert_eq!(kubectl_allowed(&argv(&["describe", "node", "--namespace=kube-system"])), Ok(()));
}

#[test]
fn a_verb_that_changes_the_cluster_is_refused_by_name() {
    let err = kubectl_allowed(&argv(&["delete", "pod", "x"])).unwrap_err();
    assert!(err.contains("not `delete`"), "got {err}");
}

#[test]
fn no_verb_at_all_is_refused() {
    let err = kubectl_allowed(&[]).unwrap_err();
    assert!(err.contains("not ``"), "got {err}");
}

#[test]
fn flags_that_pick_another_cluster_or_login_are_refused_in_any_case() {
    let err = kubectl_allowed(&argv(&["get", "--KUBECONFIG=/x"])).unwrap_err();
    assert!(err.contains("would change which cluster or which login"), "got {err}");
    let err = kubectl_allowed(&argv(&["get", "--Server", "https://x"])).unwrap_err();
    assert!(err.contains("`--Server`"), "got {err}");
}

#[test]
fn raw_token_and_short_server_flags_are_refused() {
    assert!(kubectl_allowed(&argv(&["get", "-s", "https://x"])).unwrap_err().contains("`-s`"));
    assert!(kubectl_allowed(&argv(&["get", "--token=abc"])).is_err());
}

/// KI-41403: the dashboard's metrics panels read the metrics API as `get --raw <path>`. That is a plain GET of one API path on the same cluster
/// and login, so it is served; every other use of `--raw` stays refused.
#[test]
fn the_metrics_reads_of_dash_with_a_raw_api_path_are_served() {
    for a in [
        argv(&["get", "--raw", "/apis/metrics.k8s.io/v1beta1/nodes"]),
        argv(&["get", "--raw", "/apis/metrics.k8s.io/v1beta1/pods"]),
        argv(&["get", "--raw", "/api/v1/nodes/node-1.lan/proxy/stats/summary"]),
        argv(&["get", "--raw=/apis/metrics.k8s.io/v1beta1/nodes"]),
    ] {
        assert_eq!(kubectl_allowed(&a), Ok(()), "{a:?}");
    }
}

#[test]
fn raw_is_served_only_as_a_get_of_an_api_path() {
    assert!(kubectl_allowed(&argv(&["get", "--raw", "https://evil.example/apis/x"])).is_err());
    assert!(kubectl_allowed(&argv(&["get", "--raw", "/apis/../healthz"])).is_err());
    assert!(kubectl_allowed(&argv(&["get", "--raw", "/healthz"])).is_err());
    assert!(kubectl_allowed(&argv(&["get", "--raw"])).is_err());
    assert!(kubectl_allowed(&argv(&["top", "--raw", "/apis/metrics.k8s.io/v1beta1/nodes"])).is_err());
    assert!(kubectl_allowed(&argv(&["get", "--raw", "/api/v1/nodes", "--raw", "/api/v1/pods"])).is_err());
    assert!(kubectl_allowed(&argv(&["get", "--raw", "/api/v1/nodes;rm"])).is_err());
}

#[test]
fn a_flag_after_the_verb_is_checked_too() {
    let err = kubectl_allowed(&argv(&["top", "pods", "--as=system:admin"])).unwrap_err();
    assert!(err.contains("`--as=system:admin`"), "got {err}");
}

/// KI-22002: the cluster-address route asks `-n <namespace> get svc <name>`: the value of `-n` is not the verb. The first test names the exact
/// calls of `iyakki-dash/src/cluster.rs` (found on the Lenovo: `not <namespace>` was refused).
#[test]
fn the_cluster_address_calls_of_dash_are_reads_and_pass() {
    assert_eq!(kubectl_allowed(&argv(&["-n", "monitoring", "get", "svc", "prometheus", "-o", "json"])), Ok(()));
    assert_eq!(kubectl_allowed(&argv(&["-n", "monitoring", "get", "endpoints", "prometheus", "-o", "json"])), Ok(()));
    assert_eq!(kubectl_allowed(&argv(&["get", "svc", "-A", "-o", "json"])), Ok(()));
    assert_eq!(kubectl_allowed(&argv(&["--namespace", "kube-system", "get", "pods"])), Ok(()));
    assert_eq!(kubectl_allowed(&argv(&["-o", "json", "get", "nodes"])), Ok(()));
}

#[test]
fn a_value_of_a_flag_never_hides_a_verb_that_changes_the_cluster() {
    // the value of -n is skipped, so the verb is still `delete`, or the word after a lone flag value
    assert!(kubectl_allowed(&argv(&["-n", "monitoring", "delete", "svc", "prometheus"])).unwrap_err().contains("not `delete`"));
    assert!(kubectl_allowed(&argv(&["-n", "get", "delete", "pod", "x"])).unwrap_err().contains("not `delete`"));
    assert!(kubectl_allowed(&argv(&["--namespace=get", "apply", "-f", "x"])).unwrap_err().contains("not `apply`"));
    assert!(kubectl_allowed(&argv(&["-n"])).is_err());
}

#[test]
fn base64_reads_standard_text_and_refuses_a_bad_character() {
    assert_eq!(unb64("aGk="), Ok(b"hi".to_vec()));
    assert_eq!(unb64("a!"), Err("the bytes are not valid base64".to_string()));
}
