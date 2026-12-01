use super::*;

fn tunnel() -> Tunnel {
    Tunnel {
        id: "t1".into(),
        name: "Lab".into(),
        host: "example.com".into(),
        port: 22,
        user: "pat".into(),
        key: "lab".into(),
        kind: Kind::LocalForward,
        local_port: 2222,
        target_host: "intranet.example".into(),
        target_port: 80,
        enabled: true,
        ..Default::default()
    }
}

#[test]
fn kind_default_is_local_forward_and_labels() {
    assert_eq!(Kind::default(), Kind::LocalForward);
    assert_eq!(Kind::LocalForward.label(), "one page (local forward)");
    assert_eq!(Kind::DynamicSocks.label(), "any site (SOCKS proxy)");
}

#[test]
fn kind_serializes_snake_case() {
    assert_eq!(serde_json::to_string(&Kind::DynamicSocks).unwrap(), "\"dynamic_socks\"");
    assert_eq!(serde_json::from_str::<Kind>("\"local_forward\"").unwrap(), Kind::LocalForward);
}

#[test]
fn constants_have_documented_values() {
    assert_eq!(MAX_TUNNELS, 32);
    assert_eq!(MAX_JUMPS, 3);
    assert_eq!(MIN_LOCAL_PORT, 1024);
}

#[test]
fn fixed_options_end_with_known_hosts_and_have_21_entries() {
    let v = fixed_options("/home/pat/.ssh/known_hosts");
    assert_eq!(v.len(), 21);
    assert_eq!(v[0], "BatchMode=yes");
    assert_eq!(v.last().unwrap(), "UserKnownHostsFile=/home/pat/.ssh/known_hosts");
}

#[test]
fn valid_id_accepts_t_and_digits_only() {
    assert!(valid_id("t1"));
    assert!(valid_id("t12"));
    assert!(valid_id("t1234"));
    assert!(!valid_id("t"));
    assert!(!valid_id("t12345"));
    assert!(!valid_id("x1"));
    assert!(!valid_id("t1a"));
}

#[test]
fn valid_host_accepts_names_and_addresses() {
    assert_eq!(valid_host("example.com"), Ok(()));
    assert_eq!(valid_host("192.0.2.1"), Ok(()));
    assert_eq!(valid_host("my_host-1"), Ok(()));
}

#[test]
fn valid_host_rejects_bad_names() {
    assert_eq!(valid_host(""), Err("it is empty".to_string()));
    assert!(valid_host("-x.com").is_err());
    assert!(valid_host(".x.com").is_err());
    assert!(valid_host("host.").is_err());
    assert!(valid_host("a..b").is_err());
    assert!(valid_host("a:b").is_err());
    assert!(valid_host("ex ample").is_err());
    assert!(valid_host(&"a".repeat(254)).is_err());
}

#[test]
fn valid_host_error_names_the_host() {
    assert_eq!(valid_host("a b").unwrap_err(), "`a b` is not a host name or IPv4 address (letters, digits, `.`, `-`)");
}

#[test]
fn valid_port_rejects_zero() {
    assert_eq!(valid_port(0), Err("the port is 1 to 65535".to_string()));
    assert_eq!(valid_port(22), Ok(()));
    assert_eq!(valid_port(65535), Ok(()));
}

#[test]
fn valid_user_rules() {
    assert_eq!(valid_user("pat"), Ok(()));
    assert_eq!(valid_user("a.b_c-d"), Ok(()));
    assert!(valid_user("").is_err());
    assert!(valid_user("-pat").is_err());
    assert!(valid_user("pat@host").is_err());
    assert!(valid_user(&"u".repeat(65)).is_err());
    assert!(valid_user(&"u".repeat(64)).is_ok());
}

#[test]
fn hop_jump_word_and_validate() {
    let h = Hop { host: "j1".into(), port: 2200, user: "a".into() };
    assert_eq!(h.jump_word(), "a@j1:2200");
    assert_eq!(h.validate("jump host 1"), Ok(()));
    let bad_port = Hop { host: "j1".into(), port: 0, user: "a".into() };
    assert_eq!(bad_port.validate("jump host 1").unwrap_err(), "jump host 1: the port is 1 to 65535");
    let bad_host = Hop { host: "".into(), port: 22, user: "a".into() };
    assert_eq!(bad_host.validate("jump host 2").unwrap_err(), "jump host 2: it is empty");
}

#[test]
fn default_tunnel_has_zero_port_and_local_forward() {
    let t = Tunnel::default();
    assert_eq!(t.port, 0);
    assert_eq!(t.kind, Kind::LocalForward);
    assert!(!t.enabled);
}

#[test]
fn tunnel_missing_port_deserializes_to_22() {
    let t: Tunnel = serde_json::from_str(r#"{"id":"t1","name":"Lab"}"#).unwrap();
    assert_eq!(t.port, 22);
    assert_eq!(t.name, "Lab");
}

#[test]
fn hop_missing_port_deserializes_to_22() {
    let h: Hop = serde_json::from_str(r#"{"host":"j1","user":"a"}"#).unwrap();
    assert_eq!(h.port, 22);
}

#[test]
fn validate_rejects_bad_id_first() {
    let mut t = tunnel();
    t.id = "x1".into();
    assert_eq!(t.validate(), Err("the tunnel has no valid id".to_string()));
}

#[test]
fn validate_fields_rejects_bad_names() {
    let msg = "the name is 1 to 40 letters, digits, spaces, `.`, `_` or `-`";
    let mut t = tunnel();
    t.name = "   ".into();
    assert_eq!(t.validate_fields(), Err(msg.to_string()));
    t.name = "a/b".into();
    assert_eq!(t.validate_fields(), Err(msg.to_string()));
    t.name = "n".repeat(41);
    assert_eq!(t.validate_fields(), Err(msg.to_string()));
}

#[test]
fn validate_fields_rejects_bad_host_port_user() {
    let mut t = tunnel();
    t.host = "".into();
    assert_eq!(t.validate_fields(), Err("host: it is empty".to_string()));
    let mut t = tunnel();
    t.port = 0;
    assert_eq!(t.validate_fields(), Err("host port: the port is 1 to 65535".to_string()));
    let mut t = tunnel();
    t.user = "".into();
    assert!(t.validate_fields().unwrap_err().starts_with("user: "));
}

#[test]
fn validate_fields_requires_a_key() {
    let mut t = tunnel();
    t.key = "".into();
    assert_eq!(t.validate_fields(), Err("choose a key (Settings > Git and SSH keys) or let the tunnel make one".to_string()));
}

#[test]
fn address_for_local_forward_and_socks() {
    let mut t = tunnel();
    assert_eq!(t.address(), "http://127.0.0.1:2222/");
    t.kind = Kind::DynamicSocks;
    t.local_port = 1080;
    assert_eq!(t.address(), "socks5h://127.0.0.1:1080");
}

#[test]
fn hops_lowercase_jumps_then_host() {
    let mut t = tunnel();
    t.host = "Final.Example".into();
    t.port = 22;
    t.jump = vec![Hop { host: "Jump.Example".into(), port: 2200, user: "a".into() }];
    assert_eq!(t.hops(), vec![("jump.example".to_string(), 2200), ("final.example".to_string(), 22)]);
}

#[test]
fn route_text_lists_jumps_then_destination() {
    let mut t = tunnel();
    t.host = "h".into();
    t.port = 2222;
    t.user = "pat".into();
    t.jump = vec![
        Hop { host: "j1".into(), port: 22, user: "a".into() },
        Hop { host: "j2".into(), port: 22, user: "b".into() },
    ];
    assert_eq!(t.route_text(), "j1 > j2 > pat@h:2222");
}

#[test]
fn route_text_without_jumps() {
    let mut t = tunnel();
    t.host = "h".into();
    t.port = 22;
    t.user = "pat".into();
    assert_eq!(t.route_text(), "pat@h:22");
}

#[test]
fn classify_host_key_changed() {
    assert_eq!(classify("@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@"), Fault::HostKeyChanged);
}

#[test]
fn classify_host_key_verification_failed_is_not_trusted() {
    assert_eq!(classify("Host key verification failed."), Fault::NotTrusted);
    assert_eq!(classify("Permission denied\nHost key verification failed"), Fault::NotTrusted);
}

#[test]
fn classify_address_in_use() {
    assert_eq!(classify("bind [127.0.0.1]:8080: Address already in use"), Fault::AddressInUse);
    assert_eq!(classify("Could not request local forwarding."), Fault::AddressInUse);
}

#[test]
fn classify_permission_denied() {
    assert_eq!(classify("pat@192.0.2.1: Permission denied (publickey)."), Fault::PermissionDenied);
    assert_eq!(classify("Too many authentication failures"), Fault::PermissionDenied);
}

#[test]
fn classify_refused_timeout_route_and_name() {
    assert_eq!(classify("ssh: connect to host 192.0.2.1 port 22: Connection refused"), Fault::Refused);
    assert_eq!(classify("Connection timed out"), Fault::Timeout);
    assert_eq!(classify("connect to host 192.0.2.1 port 22: No route to host"), Fault::NoRoute);
    assert_eq!(classify("ssh: Could not resolve hostname nohost.invalid: Name or service not known"), Fault::NoName);
}

#[test]
fn classify_dropped_connections() {
    assert_eq!(classify("Connection closed by 192.0.2.1 port 22"), Fault::Dropped);
    assert_eq!(classify("Connection reset by peer"), Fault::Dropped);
    assert_eq!(classify("timeout, server 192.0.2.1 not responding"), Fault::Dropped);
}

#[test]
fn classify_unknown_text_is_other() {
    assert_eq!(classify("something odd"), Fault::Other);
    assert_eq!(classify(""), Fault::Other);
}

#[test]
fn fault_retryable_only_for_transient_faults() {
    assert!(Fault::Refused.retryable());
    assert!(Fault::Timeout.retryable());
    assert!(Fault::NoRoute.retryable());
    assert!(Fault::NoName.retryable());
    assert!(Fault::Dropped.retryable());
    assert!(Fault::Other.retryable());
    assert!(!Fault::NotTrusted.retryable());
    assert!(!Fault::HostKeyChanged.retryable());
    assert!(!Fault::PermissionDenied.retryable());
    assert!(!Fault::AddressInUse.retryable());
    assert!(!Fault::KeyUnavailable.retryable());
}

#[test]
fn fault_words_mention_the_action() {
    assert!(Fault::NotTrusted.words().contains("trust it first"));
    assert!(Fault::AddressInUse.words().contains("pick another port"));
    assert!(Fault::KeyUnavailable.words().starts_with("The key could not be opened"));
}

#[test]
fn ago_buckets() {
    assert_eq!(ago(0), "just now");
    assert_eq!(ago(59), "just now");
    assert_eq!(ago(60), "1 min");
    assert_eq!(ago(3599), "59 min");
    assert_eq!(ago(3600), "1 h");
    assert_eq!(ago(86399), "23 h");
    assert_eq!(ago(86400), "1 days");
}

#[test]
fn no_site_router_routes_nothing() {
    assert_eq!(NoSiteRouter.tunnel_for("https://intranet.example/"), None);
}
