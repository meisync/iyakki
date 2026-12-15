use super::*;
use std::net::IpAddr;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}
fn t(url: &str) -> Target {
    parse_target(url).unwrap_or_else(|e| panic!("{url}: {e}"))
}
fn bind(rules: &[&str]) -> Binding {
    Binding { rules: rules.iter().map(|r| parse_rule(r, &[], false).unwrap()).collect(), any_host: false }
}
fn allowed(b: &Binding, url: &str, connected: Option<&str>) -> bool {
    matches!(b.check("tok", &t(url), connected.map(ip)), Decision::Allowed(_))
}
const PUB: &str = "93.184.216.34";

#[test]
fn a_token_to_an_unbound_host_is_refused_in_words_and_nothing_is_sent() {
    let b = bind(&["api.github.com"]);
    match b.check("github-token", &t("https://api.example.com/x"), Some(ip(PUB))) {
        Decision::Refused(w) => {
            assert!(w.contains("`github-token`") && w.contains("api.example.com") && w.contains("not allowed"), "{w}");
        }
        d => panic!("{d:?}"),
    }
    assert!(matches!(Binding::default().check("k", &t("https://api.github.com/"), Some(ip(PUB))), Decision::Refused(_)), "an entry with no binding goes nowhere");
}

#[test]
fn the_bind_card_says_the_entry_and_the_host_and_is_limited_to_three_per_chat() {
    let c = bind_card("github-token", "api.example.com");
    assert!(c.contains("The assistant wants to send `github-token` to api.example.com. Allow this host for this secret?"), "{c}");
    let mut l = CardLimit::default();
    assert!(l.offer("c1") && l.offer("c1") && l.offer("c1"));
    assert!(!l.offer("c1"), "a fourth card in the same chat is not offered");
    assert!(l.offer("c2"));
}

#[test]
fn the_userinfo_trick_good_com_at_evil_com_is_refused_and_never_read_as_good_com() {
    for u in ["https://good.com@evil.com/", "https://evil.com\\@good.com/", "https://good.com:443@evil.com/", "https://good.com%40evil.com/", "https://good.com:pw@good.com/", "https://good.com /x", "ftp://good.com/", "good.com"] {
        assert!(parse_target(u).is_err(), "{u} must not give a host");
    }
    assert_eq!(parse_target("https://good.com/x").unwrap().host, Host::Name("good.com".into()));
}

#[test]
fn a_domain_rule_matches_subdomains_and_the_exact_form_matches_only_that_host() {
    let b = bind(&["example.com"]);
    for u in ["https://example.com/", "https://api.example.com/x", "https://a.b.example.com/"] {
        assert!(allowed(&b, u, Some(PUB)), "{u}");
    }
    for u in ["https://badexample.com/", "https://example.com.evil.com/", "https://evilexample.com/", "https://example.org/"] {
        assert!(!allowed(&b, u, Some(PUB)), "{u}");
    }
    let e = bind(&["=api.example.com"]);
    assert!(allowed(&e, "https://api.example.com/", Some(PUB)));
    assert!(!allowed(&e, "https://x.api.example.com/", Some(PUB)));
    assert!(!allowed(&e, "https://example.com/", Some(PUB)));
}

#[test]
fn trailing_dots_case_and_punycode_are_normalised_before_matching() {
    let b = bind(&["example.com"]);
    assert!(allowed(&b, "https://EXAMPLE.com./x", Some(PUB)));
    assert!(allowed(&b, "https://Api.Example.COM/", Some(PUB)));
    assert_eq!(t("https://bücher.example/").host, Host::Name("xn--bcher-kva.example".into()));
    assert_eq!(t("https://münchen.de/").host, Host::Name("xn--mnchen-3ya.de".into()));
    let idn = bind(&["bücher.example"]);
    assert!(allowed(&idn, "https://xn--bcher-kva.example/", Some(PUB)));
    assert!(allowed(&idn, "https://www.bücher.example/", Some(PUB)));
    assert_eq!(idn.lines(), vec!["xn--bcher-kva.example and its subdomains, https".to_string()]);
}

#[test]
fn a_domain_that_resolves_to_127_0_0_1_or_169_254_169_254_is_refused_unless_a_range_is_also_bound() {
    let b = bind(&["good.example.com"]);
    for bad in ["127.0.0.1", "169.254.169.254", "10.1.2.3", "172.16.0.1", "192.168.1.1", "0.0.0.0", "224.0.0.1", "::1", "fe80::1", "fd00::5", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "::"] {
        assert!(!allowed(&b, "https://good.example.com/", Some(bad)), "{bad}");
    }
    assert!(allowed(&b, "https://good.example.com/", Some(PUB)));
    assert!(!allowed(&b, "https://good.example.com/", None), "a name is only allowed once the connected address is known");
    let both = bind(&["good.example.com", "10.0.0.0/24"]);
    assert!(allowed(&both, "https://good.example.com/", Some("10.0.0.7")));
    assert!(!allowed(&both, "https://good.example.com/", Some("10.0.1.7")), "outside the bound range");
    assert!(!allowed(&both, "https://good.example.com/", Some("127.0.0.1")));
    // a name never matches an IP rule by resolving into it
    let ipr = bind(&["10.0.0.0/24"]);
    assert!(!allowed(&ipr, "https://good.example.com/", Some("10.0.0.7")));
}

#[test]
fn ip_literal_tricks_hex_decimal_and_mapped_forms_are_read_as_ip_addresses() {
    assert_eq!(t("https://0x7f.1/").host, Host::Ip(ip("127.0.0.1")));
    assert_eq!(t("https://2130706433/").host, Host::Ip(ip("127.0.0.1")));
    assert_eq!(t("https://0177.0.0.1/").host, Host::Ip(ip("127.0.0.1")));
    assert_eq!(t("https://[::ffff:127.0.0.1]/").host, Host::Ip(ip("127.0.0.1")));
    assert_eq!(t("https://[::1]:8443/").host, Host::Ip(ip("::1")));
    assert!(parse_target("https://1.2.3.4.5/").is_err());
    assert!(parse_target("https://999.1.1.1/").is_err());
    // a name rule for 127.0.0.1 never matches those spellings, and the ip rule matches every spelling
    let b = bind(&["good.com"]);
    assert!(!allowed(&b, "https://2130706433/", Some("127.0.0.1")));
    let r = bind(&["127.0.0.1"]);
    assert!(allowed(&r, "https://0x7f.1/", None));
    assert!(allowed(&r, "https://[::ffff:127.0.0.1]/", None));
    assert!(!allowed(&r, "https://127.0.0.2/", None));
    // the connected address has to be the target
    assert!(!allowed(&r, "https://127.0.0.1/", Some("10.0.0.1")));
}

#[test]
fn cidr_edge_addresses_first_last_one_before_and_one_after_for_v4_and_v6() {
    let b = bind(&["10.0.0.0/24"]);
    for (a, ok) in [("10.0.0.0", true), ("10.0.0.255", true), ("10.0.0.1", true), ("9.255.255.255", false), ("10.0.1.0", false), ("10.0.0.256", false)] {
        let url = format!("https://{a}/");
        if let Ok(tg) = parse_target(&url) {
            assert_eq!(matches!(b.check("k", &tg, None), Decision::Allowed(_)), ok, "{a}");
        } else {
            assert!(!ok, "{a}");
        }
    }
    let v6 = bind(&["fd00::/16"]);
    for (a, ok) in [("fd00::", true), ("fd00:ffff:ffff:ffff:ffff:ffff:ffff:ffff", true), ("fcff:ffff:ffff:ffff:ffff:ffff:ffff:ffff", false), ("fd01::", false)] {
        assert_eq!(allowed(&v6, &format!("https://[{a}]/"), None), ok, "{a}");
    }
    let host = bind(&["192.168.1.77/32"]);
    assert!(allowed(&host, "https://192.168.1.77/", None) && !allowed(&host, "https://192.168.1.78/", None));
}

#[test]
fn ipv6_single_address_and_range_rules_match_and_a_zone_id_is_refused() {
    let one = bind(&["2001:db8::1"]);
    assert!(allowed(&one, "https://[2001:db8::1]/", None));
    assert!(allowed(&one, "https://[2001:0db8:0:0:0:0:0:1]/", None));
    assert!(!allowed(&one, "https://[2001:db8::2]/", None));
    assert_eq!(parse_target("https://[fe80::1%25eth0]/").unwrap_err(), BindError::ZoneId);
    assert_eq!(parse_target("https://[fe80::1%eth0]/").unwrap_err(), BindError::ZoneId);
    assert_eq!(parse_rule("fe80::1%eth0", &[], false).unwrap_err(), BindError::ZoneId);
}

#[test]
fn a_port_mismatch_does_not_match_and_a_port_list_matches_each_listed_port() {
    let b = bind(&["example.com"]);
    assert!(allowed(&b, "https://example.com:443/", Some(PUB)));
    assert!(!allowed(&b, "https://example.com:8443/", Some(PUB)));
    let two = Binding { rules: vec![parse_rule("example.com", &[8443, 9443], false).unwrap()], any_host: false };
    assert!(allowed(&two, "https://example.com:8443/", Some(PUB)) && allowed(&two, "https://example.com:9443/", Some(PUB)));
    assert!(!allowed(&two, "https://example.com/", Some(PUB)), "listing ports replaces the default");
    assert_eq!(two.lines(), vec!["example.com and its subdomains, ports 8443 and 9443, https".to_string()]);
}

#[test]
fn plain_http_is_refused_for_a_domain_and_needs_the_lab_network_hard_card_for_an_ip_or_range() {
    assert_eq!(parse_rule("example.com", &[], true).unwrap_err(), BindError::HttpNeedsLab);
    let lab = parse_rule("10.0.0.0/24", &[], true).unwrap();
    assert_eq!((lab.scheme, lab.lab, lab.ports.clone()), (Scheme::Http, true, vec![80]));
    let b = Binding { rules: vec![lab, parse_rule("192.168.1.5", &[], false).unwrap()], any_host: false };
    assert!(allowed(&b, "http://10.0.0.9/", None));
    assert!(!allowed(&b, "https://10.0.0.9/", None), "a lab rule is http only, https is a different rule");
    assert!(!allowed(&b, "http://192.168.1.5/", None), "plain http is refused unless the rule is a lab rule");
    assert!(allowed(&b, "https://192.168.1.5/", None));
    assert!(!allowed(&bind(&["example.com"]), "http://example.com/", Some(PUB)));
    let c = lab_card("pi-key", "the range 10.0.0.0/24");
    assert!(c.contains("unencrypted") && c.contains("`pi-key`"), "{c}");
    assert_eq!(b.lines()[0], "the range 10.0.0.0/24, lab network, plain http (not encrypted)");
}

#[test]
fn a_bare_star_a_public_suffix_and_a_zero_range_are_refused_as_rules() {
    for bad in ["*", "*.example.com", "ex*.com", "*.com", "com", "co.uk", "github.io", "0.0.0.0/0", "::/0", "10.0.0.0/7", "fd00::/15", "", "a b.com", "-x.com", "x..com"] {
        assert!(parse_rule(bad, &[], false).is_err(), "{bad:?} must be refused");
    }
    assert_eq!(parse_rule("*", &[], false).unwrap_err(), BindError::Wildcard);
    assert!(matches!(parse_rule("co.uk", &[], false).unwrap_err(), BindError::PublicSuffix(_)));
    assert!(matches!(parse_rule("10.0.0.0/7", &[], false).unwrap_err(), BindError::TooWide(_)));
    assert!(parse_rule("10.0.0.0/8", &[], false).is_ok() && parse_rule("fd00::/16", &[], false).is_ok());
    assert!(parse_rule("example.co.uk", &[], false).is_ok());
    // a range wider than /16 shows a warning with the number of addresses
    let w = wide_warning(&parse_rule("10.0.0.0/8", &[], false).unwrap()).unwrap();
    assert!(w.contains("16777216"), "{w}");
    assert!(wide_warning(&parse_rule("10.0.0.0/16", &[], false).unwrap()).is_none());
    assert!(wide_warning(&parse_rule("example.com", &[], false).unwrap()).is_none());
}

#[test]
fn the_vault_page_lists_each_rule_in_plain_words() {
    let b = Binding {
        rules: vec![parse_rule("api.github.com", &[], false).unwrap(), parse_rule("=api.example.com", &[], false).unwrap(), parse_rule("10.0.0.5", &[8443], false).unwrap(), parse_rule("fd00::/16", &[], false).unwrap()],
        any_host: false,
    };
    assert_eq!(
        b.lines(),
        vec!["api.github.com and its subdomains, https", "only api.example.com, https", "only 10.0.0.5, port 8443, https", "the range fd00::/16, https"]
    );
    let any = Binding { rules: vec![], any_host: true };
    assert!(any.lines()[0].contains("any website") && any.lines()[0].contains("warning"));
}

#[test]
fn any_host_needs_its_own_card_and_is_not_implied_by_all_entries() {
    let c = any_host_card("github-token");
    assert!(c.contains("any website the assistant can reach") && c.contains("tricks the assistant"), "{c}");
    // a binding built only from rules is never any-host, and the flag is only set through the book's own call
    let mut book = BindingBook::default();
    book.bind("k", parse_rule("example.com", &[], false).unwrap());
    assert!(!book.get("k").any_host);
    assert!(!allowed(&book.get("k"), "https://other.example.org/", Some(PUB)));
    book.allow_any_host("k");
    let b = book.get("k");
    assert!(allowed(&b, "https://other.example.org/", Some(PUB)));
    assert!(!allowed(&b, "http://other.example.org/", Some(PUB)), "even any host is https only");
    assert!(!allowed(&b, "https://other.example.org/", Some("127.0.0.1")), "and a name that points at a private address still needs a range rule");
    assert!(!allowed(&b, "https://other.example.org/", None));
    assert!(!book.get("untouched").any_host);
}

#[test]
fn the_book_binds_unbinds_lists_token_ready_entries_and_round_trips_as_json() {
    let mut book = BindingBook::default();
    book.bind("gh", parse_rule("api.github.com", &[], false).unwrap());
    book.bind("gh", parse_rule("api.github.com", &[], false).unwrap());
    assert_eq!(book.get("gh").rules.len(), 1, "the same rule twice is one rule");
    book.bind("pi", parse_rule("10.0.0.5", &[], false).unwrap());
    let names = vec!["gh".to_string(), "pi".to_string(), "unbound".to_string()];
    let ready = book.token_ready(&names);
    assert_eq!(ready.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["gh", "pi"], "an entry with no binding is not listed");
    assert_eq!(ready[0].rules, vec!["api.github.com and its subdomains, https".to_string()]);
    let json = book.to_json();
    assert!(!json.contains("secret"));
    let back = BindingBook::from_json(&json).unwrap();
    assert_eq!(back.get("gh"), book.get("gh"));
    assert!(BindingBook::from_json("not json").is_none());
    assert!(book.unbind("gh", "api.github.com and its subdomains, https"));
    assert!(!book.unbind("gh", "api.github.com and its subdomains, https"));
    assert!(book.get("gh").rules.is_empty());
}
