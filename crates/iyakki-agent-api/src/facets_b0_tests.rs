use super::*;

#[test]
fn the_quiet_env_refuses_the_sound_card_with_its_own_sentence() {
    assert_eq!(NoQuietEnv.amixer(&[]).err(), Some("unavailable: this core does not touch the sound card".to_string()));
}

#[test]
fn the_quiet_env_reports_pid_zero_and_does_nothing_on_signal_and_silence() {
    let env = NoQuietEnv;
    assert_eq!(env.own_pid(), 0);
    env.signal(1234, 15);
    env.silence(std::time::Duration::from_millis(0));
    assert_eq!(env.own_pid(), 0);
}

#[test]
fn the_registry_connection_refuses_every_request() {
    let r = NoRegistryHttp.request("GET", "registry.example", "/v2/", &[], &[]);
    assert_eq!(r.err(), Some("unavailable: this core does not reach a registry".to_string()));
}
