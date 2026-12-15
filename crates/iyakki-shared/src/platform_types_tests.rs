//! The platform services' plain data and its small rules: how an exposure is read and explained, option values, image
//! references, service states, the architectures, the address and name checks, and the retry settings. No cluster, no
//! file and no network is used.

use super::*;
use std::path::PathBuf;

fn url(kind: &str, u: &str) -> UrlInfo {
    UrlInfo { label: kind.into(), url: u.into(), kind: kind.into() }
}

#[test]
fn an_exposure_is_read_from_its_names_and_an_empty_word_is_node_port() {
    assert_eq!(Exposure::parse(""), Ok(Exposure::NodePort));
    assert_eq!(Exposure::parse(" LB "), Ok(Exposure::LoadBalancer));
    assert_eq!(Exposure::parse("cluster-ip"), Ok(Exposure::ClusterIP));
    assert_eq!(Exposure::parse("Ingress"), Ok(Exposure::Ingress));
    assert_eq!(Exposure::parse("foo"), Err("`foo` is not an exposure (ClusterIP, NodePort, LoadBalancer or Ingress)".to_string()));
}

#[test]
fn the_exposures_are_listed_node_port_first_and_have_their_words() {
    assert_eq!(Exposure::ALL, [Exposure::NodePort, Exposure::ClusterIP, Exposure::LoadBalancer, Exposure::Ingress]);
    assert_eq!(Exposure::LoadBalancer.word(), "LoadBalancer");
    assert!(Exposure::NodePort.explain().contains("anyone on your network can reach it"));
    assert!(Exposure::ClusterIP.explain().starts_with("only pods inside the cluster"));
}

#[test]
fn an_exposure_is_stored_as_its_plain_name() {
    assert_eq!(serde_json::to_string(&Exposure::LoadBalancer).unwrap(), "\"LoadBalancer\"");
    assert_eq!(serde_json::from_str::<Exposure>("\"Ingress\"").unwrap(), Exposure::Ingress);
}

#[test]
fn an_option_definition_keeps_what_it_is_given() {
    let o = OptionDef::new("storage", "Storage", "How much disk", OptKind::Size, "10Gi");
    assert_eq!((o.key.as_str(), o.label.as_str(), o.default.as_str()), ("storage", "Storage", "10Gi"));
    assert_eq!(o.kind, OptKind::Size);
    assert_eq!(OptKind::Choice(vec!["a".into()]), OptKind::Choice(vec!["a".into()]));
}

#[test]
fn an_option_value_is_trimmed_and_missing_ones_read_as_empty() {
    let mut o = Options::default();
    o.set("name", "  gitea  ");
    assert_eq!(o.get("name"), "gitea");
    assert_eq!(o.get("nothing"), "");
    assert!(!o.flag("nothing"));
}

#[test]
fn an_option_flag_is_on_for_yes_true_one_and_on_only() {
    let mut o = Options::default();
    for (v, on) in [("true", true), ("yes", true), ("1", true), ("on", true), ("no", false), ("off", false), ("", false)] {
        o.set("f", v);
        assert_eq!(o.flag("f"), on, "value {v:?}");
    }
}

#[test]
fn options_from_json_keep_text_booleans_and_numbers_and_skip_the_rest() {
    let v = serde_json::json!({"a": "x", "b": true, "c": 3, "d": null, "e": [1]});
    let o = Options::from_json(&v);
    assert_eq!((o.get("a"), o.get("b"), o.get("c")), ("x", "true", "3"));
    assert_eq!(o.0.len(), 3, "null and lists are left out");
    assert!(Options::from_json(&serde_json::json!("not an object")).0.is_empty());
}

#[test]
fn an_image_is_referenced_by_digest_when_it_has_one_and_by_tag_otherwise() {
    let img = ImageRef::new("docker.io/gitea/gitea:1.24.5-rootless", &["amd64"]);
    assert_eq!(img.reference(), "docker.io/gitea/gitea:1.24.5-rootless");
    let pinned = ImageRef { digest: Some("sha256:abc".into()), ..img.clone() };
    assert_eq!(pinned.reference(), "docker.io/gitea/gitea@sha256:abc", "the tag is dropped when the digest is used");
    let no_tag = ImageRef { image: "localhost:5000/x".into(), digest: Some("sha256:def".into()), archs: vec![] };
    assert_eq!(no_tag.reference(), "localhost:5000/x@sha256:def", "a port in the host is not a tag");
}

#[test]
fn an_image_name_for_a_mirror_drops_only_the_default_registry() {
    let a = ImageRef::new("docker.io/gitea/gitea:1.24.5-rootless", &[]);
    assert_eq!(a.repo_and_tag(), "gitea/gitea:1.24.5-rootless");
    let b = ImageRef::new("quay.io/x/y:1", &[]);
    assert_eq!(b.repo_and_tag(), "quay.io/x/y:1");
}

#[test]
fn a_service_state_has_a_word_and_a_status_line_counts_its_pods() {
    assert_eq!(SvcState::Unreachable.word(), "cluster unreachable");
    assert_eq!(SvcState::Connected.word(), "connected");
    let s = Status { state: SvcState::Running, ready: 1, desired: 2, pods: vec![], live_images: vec![], notes: vec![], reachable: None };
    assert_eq!(s.line(), "running (1/2 ready)");
    let down = Status { state: SvcState::Unreachable, ready: 0, desired: 0, ..s };
    assert_eq!(down.line(), "cluster unreachable (0/0 ready)");
}

#[test]
fn an_installed_service_finds_its_web_address_and_its_token_entry() {
    assert_eq!(Installed::default().web_url(), None);
    let i = Installed { urls: vec![url("api", "http://x:1"), url("web", "http://x:3000")], vault: vec!["svc.a.pw".into(), "svc.a.token".into()], ..Default::default() };
    assert_eq!(i.web_url(), Some("http://x:3000"));
    assert_eq!(i.token_vault(), Some("svc.a.token"));
}

#[test]
fn an_architecture_is_read_from_kubernetes_or_uname_words() {
    assert_eq!(Arch::parse("amd64"), Some(Arch::X86_64));
    assert_eq!(Arch::parse("x86_64"), Some(Arch::X86_64));
    assert_eq!(Arch::parse("arm64"), Some(Arch::Aarch64));
    assert_eq!(Arch::parse("aarch64"), Some(Arch::Aarch64));
    assert_eq!(Arch::parse("riscv64"), None);
}

#[test]
fn an_architecture_has_its_folder_word_its_node_word_and_its_target() {
    assert_eq!((Arch::X86_64.uname(), Arch::X86_64.node()), ("x86_64", "amd64"));
    assert_eq!((Arch::Aarch64.uname(), Arch::Aarch64.node()), ("aarch64", "arm64"));
    assert_eq!(Arch::Aarch64.triple(), "aarch64-unknown-linux-musl");
    assert_eq!(Arch::X86_64.triple(), "x86_64-unknown-linux-musl");
}

#[test]
fn an_elf_machine_number_names_its_architecture() {
    assert_eq!(Arch::from_machine(62), Some(Arch::X86_64));
    assert_eq!(Arch::from_machine(183), Some(Arch::Aarch64));
    assert_eq!(Arch::from_machine(3), None);
}

#[test]
fn where_a_file_came_from_has_a_plain_description() {
    assert_eq!(Origin::Shipped.word(), "shipped with this install");
    assert_eq!(Origin::Cache.word(), "kept in your IYAKKI data folder");
    assert_eq!(Origin::Source.word(), "built in the source tree");
}

#[test]
fn an_address_for_a_registry_must_be_http_or_https_with_no_path() {
    assert_eq!(normalize_url("http://192.168.1.10:3000/"), Ok("http://192.168.1.10:3000".to_string()));
    assert_eq!(normalize_url("https://git.example.org"), Ok("https://git.example.org".to_string()));
    assert_eq!(normalize_url("ftp://x"), Err("the address must start with http:// or https://".to_string()));
    assert_eq!(normalize_url("nohost"), Err("the address must start with http:// or https://".to_string()));
    assert!(normalize_url("http://x/path").unwrap_err().starts_with("give the address without a path"));
    assert!(normalize_url("http://user@x").unwrap_err().starts_with("give the address without a path"));
    assert_eq!(normalize_url("http://bad_name"), Err("`bad_name` is not a host name or address".to_string()));
}

#[test]
fn a_dns_label_is_lower_case_letters_digits_and_inner_dashes_up_to_63() {
    assert!(dns_label("gitea-1"));
    assert!(dns_label(&"a".repeat(63)));
    assert!(!dns_label(&"a".repeat(64)));
    assert!(!dns_label("-x"));
    assert!(!dns_label("x-"));
    assert!(!dns_label("Upper"));
    assert!(!dns_label(""));
}

#[test]
fn a_typed_path_loses_its_quotes_and_keeps_its_folders() {
    assert_eq!(expand_typed("\"/srv/data\""), PathBuf::from("/srv/data"));
    assert_eq!(expand_typed(" 'c' "), PathBuf::from("c"));
    assert_eq!(expand_typed("relative/x"), PathBuf::from("relative/x"));
}

#[test]
fn the_retry_settings_wait_longer_for_a_new_cluster_and_not_at_all_for_none() {
    assert_eq!((Wait::REAL.tries, Wait::REAL.pause), (12, Duration::from_secs(5)));
    assert_eq!((Wait::CLUSTER_START.tries, Wait::CLUSTER_START.pause), (24, Duration::from_secs(5)));
    assert_eq!((Wait::NONE.tries, Wait::NONE.pause), (1, Duration::ZERO));
}

#[test]
fn the_connection_options_default_to_a_private_https_repo_without_replacing_origin() {
    let o = ConnectOpts::default();
    assert_eq!(o.repo, "");
    assert!(o.private && !o.replace_origin);
    assert_eq!(o.transport, Transport::Https);
    assert_ne!(Transport::Https, Transport::Ssh);
}

#[test]
fn an_installed_record_reads_back_from_json_with_its_defaults_for_missing_fields() {
    let i = Installed { id: "gitea-ai".into(), workspaces: vec![WsLink { workspace: "w".into(), repo_url: "http://x/w.git".into() }], ..Default::default() };
    let text = serde_json::to_string(&i).unwrap();
    let back: Installed = serde_json::from_str(&text).unwrap();
    assert_eq!(back, i);
    let partial: Installed = serde_json::from_str(r#"{"id":"x","connected":true}"#).unwrap();
    assert!(partial.connected && partial.urls.is_empty() && partial.note.is_empty());
}
