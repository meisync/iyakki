//! Unit tests for the quiet values of the facets the core does not serve over the UI socket.

use super::*;
use crate::LostErr;
use iyakki_core_api::soundtypes::CueOut;

const SENTENCE: &str = "not served over the UI socket";

#[test]
fn the_unserved_cue_output_refuses_ready_and_play_with_the_socket_sentence() {
    let u = Unserved;
    assert_eq!(CueOut::ready(&u), Err(SENTENCE.to_string()));
    assert_eq!(CueOut::play(&u, &[1, 2, 3]), Err(SENTENCE.to_string()));
}

#[test]
fn a_lost_cue_output_is_the_unserved_one() {
    let c = <Arc<dyn CueOut> as Lost>::lost("x");
    assert_eq!(c.ready(), Err(SENTENCE.to_string()));
}

#[test]
fn a_lost_compute_radio_and_model_server_are_the_first_state() {
    assert!(matches!(<iyakki_shared::gpu_steps::Compute as Lost>::lost("x"), iyakki_shared::gpu_steps::Compute::Cpu));
    assert!(matches!(<iyakki_shared::ollama::OllamaState as Lost>::lost("x"), iyakki_shared::ollama::OllamaState::Stopped));
    assert!(matches!(<iyakki_shared::cluster::ClusterState as Lost>::lost("x"), iyakki_shared::cluster::ClusterState::Stopped));
    assert!(matches!(<iyakki_tile_api::radio::RadioState as Lost>::lost("x"), iyakki_tile_api::radio::RadioState::Idle));
}

#[test]
fn a_lost_cluster_service_is_not_installed() {
    assert!(matches!(<iyakki_shared::k3sdev::Svc as Lost>::lost("x"), iyakki_shared::k3sdev::Svc::NotInstalled));
}

#[test]
fn a_lost_vault_problem_is_other_with_the_reason() {
    let p = <iyakki_shared::authcodes::VaultProblem as LostErr>::lost("bad");
    assert!(matches!(p, iyakki_shared::authcodes::VaultProblem::Other(ref m) if m == "bad"));
}

#[test]
fn a_lost_float_block_is_all_zeros() {
    assert_eq!(<[f32; 28] as Lost>::lost("x"), [0.0f32; 28]);
}

#[test]
fn the_lost_policy_is_the_guest_template() {
    assert_eq!(<iyakki_sec::policy::Policy as Lost>::lost("x"), iyakki_sec::policy::Role::Guest.template());
}

#[test]
fn a_lost_private_store_report_is_not_installed_and_finds_nothing() {
    let r = <iyakki_shared::privatemanage::Report as Lost>::lost("x");
    assert!(matches!(r.state, iyakki_shared::privatemanage::StoreState::NotInstalled));
    assert!(r.record.is_none());
    assert!(r.namespace.is_empty());
}
