//! The model host's pure parts: which addresses count as the local network, how a typed address is read, the setup steps and
//! the memory guide, the answers of a model server read from bytes, the Kubernetes objects that point at a host, and the
//! error words. No socket is opened and no cluster is called.

use super::*;
use std::net::Ipv4Addr;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn host(address: &str) -> Host {
    Host { id: "mac-studio".into(), nickname: "studio".into(), preset: Preset::Mac, address: address.into(), port: 11434, in_cluster: false, public_ok: false }
}

#[test]
fn private_link_local_and_loopback_addresses_are_local() {
    assert!(is_local_ip(ip("192.168.1.20")));
    assert!(is_local_ip(ip("10.0.0.5")));
    assert!(is_local_ip(ip("127.0.0.1")));
    assert!(is_local_ip(ip("169.254.1.1")));
    assert!(!is_local_ip(ip("192.0.2.1")));
}

#[test]
fn ipv6_loopback_link_local_and_unique_local_are_local_and_global_is_not() {
    assert!(is_local_ip(ip("::1")));
    assert!(is_local_ip(ip("fe80::1")));
    assert!(is_local_ip(ip("fd00::1")));
    assert!(!is_local_ip(ip("2001:db8::1")));
}

#[test]
fn a_local_name_is_one_word_or_a_local_domain() {
    assert!(is_local_name("studio"));
    assert!(is_local_name("studio.local"));
    assert!(is_local_name("box.lan"));
    assert!(is_local_name("studio.local."), "a trailing dot is ignored");
    assert!(!is_local_name("example.com"));
    assert!(!is_local_name(""));
}

#[test]
fn presets_have_their_titles_prefixes_and_machine_words() {
    assert_eq!(Preset::ALL, [Preset::Mac, Preset::Pc]);
    assert_eq!(Preset::Mac.prefix(), "mac");
    assert_eq!(Preset::Pc.prefix(), "host");
    assert_eq!(Preset::Pc.machine(), "computer");
    assert_eq!(Preset::Mac.label(), MAC_LABEL);
    assert_eq!(Preset::Pc.title(), "Another computer with a GPU");
}

#[test]
fn each_server_app_has_its_port_and_licence() {
    assert_eq!(ServerApp::ALL.len(), 4);
    assert_eq!(ServerApp::Ollama.default_port(), 11434);
    assert_eq!(ServerApp::LmStudio.default_port(), 1234);
    assert_eq!(ServerApp::LlamaCpp.default_port(), 8080);
    assert_eq!(ServerApp::MlxLm.default_port(), 8080);
    assert_eq!(ServerApp::Ollama.licence(), "MIT");
    assert!(ServerApp::LmStudio.licence().starts_with("free to use, but proprietary"));
}

#[test]
fn server_steps_end_with_the_port_on_both_kinds_of_machine() {
    for app in ServerApp::ALL {
        assert_eq!(app.steps(Preset::Mac).len(), 4, "{:?}", app);
        assert_eq!(app.steps(Preset::Pc).len(), 4, "{:?}", app);
    }
    let mac_last = ServerApp::Ollama.steps(Preset::Mac).pop().unwrap();
    assert!(mac_last.contains("Type it here with port 11434."), "{mac_last}");
    let pc = ServerApp::Ollama.steps(Preset::Pc);
    assert!(pc[1].contains("OLLAMA_HOST=0.0.0.0:11434"));
    assert!(pc[3].starts_with("Then find the computer's address"));
}

#[test]
fn the_bind_tip_names_the_server_its_own_way() {
    assert!(ServerApp::Ollama.bind_tip().contains("OLLAMA_HOST=<the Mac's network address>:11434"));
    assert!(ServerApp::LlamaCpp.bind_tip().starts_with("Use --host <the Mac's network address>"));
}

#[test]
fn the_memory_guide_has_six_rows_and_a_line_for_each() {
    let lines = ram_table_lines();
    assert_eq!(lines.len(), RAM_TABLE.len());
    assert_eq!(lines[0], "8 GB: up to about 3 to 4 GB of model: 3B to 4B models (4-bit). Close other programs.");
    assert_eq!(RAM_TABLE[5].0, 128);
}

#[test]
fn a_model_fits_when_model_and_cache_leave_four_gigabytes_for_the_system() {
    assert!(fits(16.0, 10.0, 2.0), "12 GB of 16 with 4 GB kept for the system");
    assert!(!fits(16.0, 10.5, 2.0));
}

#[test]
fn a_target_builds_its_base_address_and_brackets_ipv6() {
    let t = Target { host: "192.168.1.20".into(), port: 11434 };
    assert_eq!(t.base_url(), "http://192.168.1.20:11434/v1");
    let v6 = Target { host: "fe80::1".into(), port: 1234 };
    assert_eq!(v6.base_url(), "http://[fe80::1]:1234/v1");
}

#[test]
fn a_typed_address_is_read_with_or_without_a_port_and_a_scheme() {
    assert_eq!(parse_target("192.168.1.20", 11434, false), Ok(Target { host: "192.168.1.20".into(), port: 11434 }));
    assert_eq!(parse_target("http://studio.local:8080/v1", 11434, false), Ok(Target { host: "studio.local".into(), port: 8080 }));
    assert_eq!(parse_target("[fe80::1]:1234", 11434, false), Ok(Target { host: "fe80::1".into(), port: 1234 }));
    assert_eq!(parse_target("fe80::1", 8080, false), Ok(Target { host: "fe80::1".into(), port: 8080 }), "a bare IPv6 address takes the default port");
    assert_eq!(parse_target("Studio.Local.", 1, false), Ok(Target { host: "studio.local".into(), port: 1 }), "lower case, no trailing dot");
}

#[test]
fn a_typed_address_that_is_not_usable_gets_a_plain_reason() {
    assert!(parse_target("https://studio.local", 1, false).unwrap_err().starts_with("Use http://"));
    assert!(parse_target("   ", 1, false).unwrap_err().starts_with("Type the address of the machine"));
    assert_eq!(parse_target("user@192.168.1.2", 1, false).unwrap_err(), "Type only the address, without a user name.");
    assert_eq!(parse_target("192.168.1.20:0", 1, false).unwrap_err(), "The port is a number from 1 to 65535.");
    assert_eq!(parse_target("192.168.1.1:70000", 1, false).unwrap_err(), "The port is a number from 1 to 65535.");
    assert!(parse_target("0.0.0.0", 1, false).unwrap_err().starts_with("That is not the address of a machine"));
    assert_eq!(parse_target("bad name!", 1, false).unwrap_err(), "That does not look like an address or a machine name.");
    assert_eq!(parse_target("[fe80::1]x", 1, false).unwrap_err(), "Nothing may follow the closing ] except :port.");
}

#[test]
fn an_outside_address_needs_the_public_confirmation() {
    let err = parse_target("192.0.2.1", 1, false).unwrap_err();
    assert!(err.starts_with("192.0.2.1 is not on your local network."), "{err}");
    assert_eq!(parse_target("192.0.2.1", 1, true), Ok(Target { host: "192.0.2.1".into(), port: 1 }));
}

#[test]
fn tokens_per_second_needs_tokens_and_a_window_of_at_least_five_milliseconds() {
    assert_eq!(tokens_per_second(100, 2000), Some(50.0));
    assert_eq!(tokens_per_second(0, 1000), None);
    assert_eq!(tokens_per_second(5, 4), None);
}

#[test]
fn the_model_list_is_read_from_the_openai_shape() {
    let body = br#"{"data":[{"id":"llama3.2"},{"id":"qwen-7b"},{"object":"model"}]}"#;
    assert_eq!(parse_models(body).unwrap(), vec!["llama3.2".to_string(), "qwen-7b".to_string()]);
}

#[test]
fn a_model_list_that_is_not_one_says_what_it_looks_like() {
    assert_eq!(parse_models(b"<html>").unwrap_err(), TestError::NotOpenAi("the answer is a web page, not JSON".into()));
    assert_eq!(parse_models(b"").unwrap_err(), TestError::NotOpenAi("the answer is a web page, not JSON".into()));
    assert_eq!(parse_models(b"{\"x\":1}").unwrap_err(), TestError::NotOpenAi("no \"data\" list in the answer".into()));
    assert_eq!(parse_models(b"not json").unwrap_err(), TestError::BadJson);
}

#[test]
fn the_default_model_is_a_chat_model_and_falls_back_to_the_first() {
    let models: Vec<String> = ["bge-m3", "llama3", "qwen"].iter().map(|s| s.to_string()).collect();
    assert_eq!(pick_default(&models), Some("llama3".to_string()));
    let only_embeddings: Vec<String> = ["bge-m3", "whisper-1"].iter().map(|s| s.to_string()).collect();
    assert_eq!(pick_default(&only_embeddings), Some("bge-m3".to_string()));
    assert_eq!(pick_default(&[]), None);
}

#[test]
fn a_streamed_chat_answer_is_joined_and_counted_from_the_usage() {
    let body = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}],\"usage\":{\"completion_tokens\":2}}\n\ndata: [DONE]\n";
    let s = parse_chat(body, 10, 110).unwrap();
    assert_eq!(s.text, "Hello");
    assert_eq!((s.tokens, s.exact), (2, true));
    assert_eq!((s.first_ms, s.total_ms), (10, 110));
    assert_eq!(s.tokens_per_s, Some(10.0), "one word after the first, over the 100 ms after the first word");
}

#[test]
fn a_whole_chat_answer_is_read_and_timed_over_the_request() {
    let body = br#"{"choices":[{"message":{"content":"Four."}}],"usage":{"completion_tokens":3}}"#;
    let s = parse_chat(body, 5, 500).unwrap();
    assert_eq!((s.text.as_str(), s.tokens, s.exact), ("Four.", 3, true));
    assert_eq!(s.tokens_per_s, Some(6.0));
}

#[test]
fn a_chat_answer_without_usage_is_counted_from_its_pieces() {
    let body = b"data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n";
    let s = parse_chat(body, 1, 2).unwrap();
    assert_eq!((s.tokens, s.exact), (1, false));
}

#[test]
fn a_chat_answer_that_is_an_error_or_empty_is_refused_in_words() {
    assert_eq!(parse_chat(b"data: {\"error\":{\"message\":\"boom\"}}\n", 1, 2), Err("boom".to_string()));
    assert_eq!(parse_chat(b"data: [DONE]\n", 1, 2), Err("the model answered with nothing".to_string()));
    assert_eq!(parse_chat(b"hello", 1, 2), Err("the chat answer is not JSON".to_string()));
}

#[test]
fn chunked_transfer_is_undone_and_a_bad_size_stops_it() {
    assert_eq!(decode_chunked(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n"), b"Wikipedia".to_vec());
    assert!(decode_chunked(b"zz\r\nabc").is_empty());
}

#[test]
fn a_saved_host_is_written_as_json_and_reads_back_equal() {
    let h = host("192.168.1.20");
    let back: Host = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
    assert_eq!(back, h);
    let old: Host = serde_json::from_str(r#"{"id":"mac-a","nickname":"a","preset":"Pc","address":"x.local","port":1}"#).unwrap();
    assert!(!old.in_cluster && !old.public_ok, "a file without the two flags reads them as off");
}

#[test]
fn a_host_is_reached_at_its_address_and_by_its_cluster_name() {
    let h = host("192.168.1.20");
    assert_eq!(h.target(), Target { host: "192.168.1.20".into(), port: 11434 });
    assert_eq!(h.cluster_url(), "http://mac-studio:11434/v1");
    assert_eq!(h.label(), MAC_LABEL);
}

#[test]
fn a_port_has_a_likely_server_name() {
    assert_eq!(port_hint(11434), "Ollama");
    assert_eq!(port_hint(8080), "llama.cpp or MLX-LM");
    assert_eq!(port_hint(1234), "LM Studio");
    assert_eq!(port_hint(9999), "a model server");
}

#[test]
fn a_scan_stays_on_the_local_slash_24_without_this_machine() {
    let t = scan_targets(Ipv4Addr::new(192, 168, 1, 20), 24);
    assert_eq!(t.len(), 253, "254 hosts less this machine");
    assert!(!t.contains(&Ipv4Addr::new(192, 168, 1, 20)));
    assert!(t.contains(&Ipv4Addr::new(192, 168, 1, 1)));
    assert!(!t.contains(&Ipv4Addr::new(192, 168, 1, 0)) && !t.contains(&Ipv4Addr::new(192, 168, 1, 255)));
    assert!(scan_targets(Ipv4Addr::new(192, 0, 2, 1), 24).is_empty(), "a public address scans nothing");
}

#[test]
fn a_service_for_an_address_has_endpoints_and_one_for_a_name_is_external() {
    let by_ip = service_manifest(&host("192.168.1.20"));
    assert!(by_ip.contains("type: ClusterIP") && by_ip.contains("kind: Endpoints") && by_ip.contains("- ip: 192.168.1.20"));
    assert!(by_ip.contains("namespace: iyakki-ai"));
    let by_name = service_manifest(&host("studio.local"));
    assert!(by_name.contains("type: ExternalName") && by_name.contains("externalName: studio.local"));
    assert!(!by_name.contains("kind: Endpoints"));
}

#[test]
fn the_network_rule_example_allows_only_the_host_and_port() {
    let rule = network_policy_example(&host("192.168.1.20"));
    assert!(rule.contains("cidr: 192.168.1.20/32"));
    assert!(rule.contains("port: 11434"));
    assert!(network_policy_example(&host("studio.local")).contains("cidr: <the host's address>/32"));
}

#[test]
fn the_check_pod_fetches_the_model_list_from_the_cluster_name() {
    let (name, manifest) = test_pod_manifest(&host("192.168.1.20"));
    assert_eq!(name, "mac-studio-check");
    assert!(manifest.contains("http://mac-studio:11434/v1/models"));
    assert!(manifest.contains("allowPrivilegeEscalation: false") && manifest.contains("automountServiceAccountToken: false"));
}

#[test]
fn a_failed_test_says_what_to_check_in_plain_words() {
    assert!(TestError::Refused("192.168.1.20:11434".into()).message().starts_with("Nothing is listening at 192.168.1.20:11434."));
    assert!(TestError::Unauthorized.message().starts_with("The server answered 401"));
    assert_eq!(TestError::Other("plain".into()).message(), "plain");
    assert_eq!(net_error(NetErr::Timeout, &Target { host: "h".into(), port: 1 }), TestError::Timeout("h:1".into()));
}

#[test]
fn a_test_report_summary_gives_the_speed_or_the_chat_problem() {
    let base = TestReport { models: vec!["a".into(), "b".into()], default_model: Some("llama3".into()), list_ms: 12, chat: None, chat_error: None };
    assert_eq!(base.summary(), "Reachable: 2 model(s) listed in 12 ms");
    let failed = TestReport { chat_error: Some("boom".into()), ..base.clone() };
    assert_eq!(failed.summary(), "Reachable: 2 model(s) listed in 12 ms; the test chat failed: boom");
    let good = TestReport { chat: Some(ChatStats { tokens: 10, exact: true, text: String::new(), first_ms: 100, total_ms: 2000, tokens_per_s: Some(5.0) }), ..base };
    assert_eq!(good.summary(), "Reachable: 2 model(s) listed in 12 ms; llama3 answered 10 tokens in 2.0 s, first words after 100 ms, about 5.0 tokens/s");
}

#[test]
fn a_scan_hit_is_one_line_for_the_page() {
    let open = Found { ip: ip("192.168.1.20"), port: 11434, hint: "Ollama", open: true, models: 3 };
    assert_eq!(open.line(), "192.168.1.20:11434  Ollama  3 model(s)");
    let closed = Found { open: false, ..open };
    assert_eq!(closed.line(), "192.168.1.20:11434  Ollama  wants an API key");
}
