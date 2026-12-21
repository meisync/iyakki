//! The golden guard of the Developer mode page (F-SDK-720): every call of `DevPairing`, `DevTrust` and `DevRelay` is either served over the socket (and
//! has an arm in the core's object and an override in the UI's end) or is listed in `CORE_ONLY` with a reason. A call added to a trait that is in neither
//! place fails here by name, so it cannot fall back to the quiet default of the trait unnoticed. The checker is itself tested on synthetic text.

use super::*;
use iyakki_agent_api::NoDev;

const TRAITS: &str = include_str!("../../iyakki-agent-api/src/facets_dev.rs");
const THIS_FILE: &str = include_str!("served_devmode_api.rs");

/// The methods of the three traits, in source order, from the text of the file that declares them.
fn trait_methods(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("pub trait ") {
            inside = ["DevPairing", "DevTrust", "DevRelay"].iter().any(|t| rest.starts_with(t));
            continue;
        }
        if l == "}" {
            inside = false;
        }
        if inside {
            if let Some(rest) = l.strip_prefix("    fn ") {
                if let Some((name, _)) = rest.split_once('(') {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

/// What is wrong: a trait method that is neither served nor core-only, one that is both, and a served or core-only name no trait has.
fn gaps(methods: &[String], served: &[(&str, &[&str])], core_only: &[(&str, &str)]) -> Vec<String> {
    let served_names: Vec<&str> = served.iter().flat_map(|(_, m)| m.iter().copied()).collect();
    let mut bad = Vec::new();
    for m in methods {
        let s = served_names.iter().filter(|x| **x == m).count();
        let c = core_only.iter().filter(|(x, _)| x == m).count();
        match (s, c) {
            (0, 0) => bad.push(format!("{m} is neither served nor listed in CORE_ONLY: the page would get the quiet default")),
            (1, 0) | (0, 1) => {}
            _ => bad.push(format!("{m} is served or listed more than once")),
        }
    }
    for n in served_names.iter().copied().chain(core_only.iter().map(|(n, _)| *n)) {
        if !methods.iter().any(|m| m == n) {
            bad.push(format!("{n} is served or listed but no trait has it"));
        }
    }
    for (n, why) in core_only {
        if why.len() < 20 {
            bad.push(format!("{n}: a reason is a sentence"));
        }
    }
    bad
}

#[test]
fn every_call_of_the_developer_mode_traits_is_served_or_listed_as_core_only() {
    let methods = trait_methods(TRAITS);
    assert!(methods.len() >= 50, "the trait reader found {} methods", methods.len());
    let bad = gaps(&methods, SERVED, CORE_ONLY);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_guard_sees_a_new_method_a_double_entry_and_a_phantom_name() {
    let text = "pub trait DevPairing: Send + Sync {\n    fn pairing(&self) -> Option<Pairing> {\n        None\n    }\n    fn brand_new(&self) {}\n}\npub trait Other {\n    fn not_ours(&self) {}\n}\npub trait DevRelay: Send + Sync {\n    fn sessions(&self) -> usize {\n        0\n    }\n}\n";
    let methods = trait_methods(text);
    assert_eq!(methods, vec!["pairing", "brand_new", "sessions"]);
    let bad = gaps(&methods, &[("DevModePairing", &["pairing", "ghost"]), ("DevModeRelay", &["sessions", "pairing"])], &[("sessions", "too short")]);
    assert!(bad.iter().any(|b| b.starts_with("brand_new is neither")), "{bad:?}");
    assert!(bad.iter().any(|b| b.starts_with("pairing is served or listed more than once")), "{bad:?}");
    assert!(bad.iter().any(|b| b.starts_with("sessions is served or listed more than once")), "{bad:?}");
    assert!(bad.iter().any(|b| b.starts_with("ghost is served")), "{bad:?}");
    assert!(bad.iter().any(|b| b.contains("a reason is a sentence")), "{bad:?}");
}

#[test]
fn every_served_call_has_an_arm_in_its_object_and_an_override_in_the_ui_end() {
    let host = crate::Host::new();
    let reg = Registry { host: &host, conn: 1 };
    let objs = serve_devmode_api(Arc::new(NoDev));
    let ui_end = THIS_FILE.split("pub struct RemoteDevModeApi").nth(1).and_then(|t| t.split("#[cfg(test)]").next()).expect("the UI's end");
    for (i, (iface, calls)) in SERVED.iter().enumerate() {
        assert_eq!(IFACES[i], *iface);
        let Obj::Served(o) = &objs[i] else { panic!("{iface} is not a served object") };
        assert_eq!(o.iface(), *iface);
        for c in *calls {
            // the arm exists: whatever else goes wrong with empty arguments, the call is known
            let e = o.serve(&reg, c, json!([])).err().unwrap_or_default();
            assert!(!e.contains("has no call"), "{iface}::{c} has no arm in the core's object");
            assert!(ui_end.contains(&format!("    fn {c}(")), "{iface}::{c} is not overridden in the UI's end: the page would get the quiet default");
        }
        assert!(o.serve(&reg, "not_a_call", json!([])).unwrap_err().contains("has no call not_a_call"));
    }
}

#[test]
fn every_call_that_changes_something_and_takes_a_policy_has_its_rule() {
    // the calls that carry a policy slot on the wire are exactly the ones with a `Policy` in the traits: the core rebuilds it from the account
    let with_policy: Vec<String> = TRAITS.split("/// All of developer mode").next().unwrap().lines().filter(|l| l.starts_with("    fn ") && l.contains("_policy: &Policy")).filter_map(|l| l.strip_prefix("    fn ")?.split_once('(').map(|(n, _)| n.to_string())).collect();
    assert!(with_policy.len() >= 25, "{} calls take a policy", with_policy.len());
    for m in &with_policy {
        let iface = SERVED.iter().find(|(_, c)| c.contains(&m.as_str())).map(|(i, _)| *i).unwrap_or_else(|| panic!("{m} takes a policy and is not served"));
        let r = crate::served_auth::RULES.iter().find(|r| r.iface == iface && r.method == m).unwrap_or_else(|| panic!("{iface}::{m} has no served_auth rule"));
        assert_eq!(r.user, Some(0), "{iface}::{m}: the first argument names the account");
        assert!(matches!(r.claims, [crate::served_auth::Claim::Policy(1)]), "{iface}::{m}: the policy is the core's reading");
    }
}

#[test]
fn the_types_the_page_needs_cross_as_plain_data() {
    use iyakki_shared::devmode_types::pairings::Pairing as P;
    use iyakki_shared::devmode_types::sessions::SessionInfo as S;
    let s = S { id: 3, computer: "laptop".into(), account: "ann".into(), scope: Scope::Shell.id(), what: "shell".into(), started: 9 };
    let back: S = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    assert_eq!(back, s);
    let mut bad = serde_json::to_value(&s).unwrap();
    bad["scope"] = json!("root");
    assert!(serde_json::from_value::<S>(bad).is_err(), "a scope that is not one is refused");
    let p = P { name: "laptop".into(), account: "ann".into(), key_short: "ab12".into(), added: 1, last_used: 2, scopes: vec!["debug".into()], api_scopes: vec![], core_scopes: vec![], shell_auto_until: Some(5), restart_grant: true, sessions: vec![s] };
    assert_eq!(serde_json::from_value::<P>(serde_json::to_value(&p).unwrap()).unwrap(), p);
    for f in [TrustFor::Kept, TrustFor::Hours(4)] {
        assert_eq!(serde_json::from_value::<TrustFor>(serde_json::to_value(f).unwrap()).unwrap(), f);
    }
    let w = FwWant { on: true, until: 4, port: 7979, peers: vec!["10.0.0.2".into()], pair_until: 6, network_wide: true, ssh: true, wide: vec![] };
    assert_eq!(serde_json::from_value::<FwWant>(serde_json::to_value(&w).unwrap()).unwrap(), w);
    let t = TrustedView { computer: "c".into(), by: "ann".into(), level: TrustLevel::Patches, until: 0 };
    assert_eq!(serde_json::from_value::<TrustedView>(serde_json::to_value(&t).unwrap()).unwrap(), t);
    let r = RestartView { computer: "c".into(), by: "ann".into(), until: 3, awaiting_start: true, persist: false };
    assert_eq!(serde_json::from_value::<RestartView>(serde_json::to_value(&r).unwrap()).unwrap(), r);
}

#[test]
fn a_scope_id_the_core_does_not_know_is_refused_by_name() {
    assert_eq!(scope_of("kube:write"), Ok(Scope::KubeWrite));
    assert!(scope_of("everything").unwrap_err().contains("not a developer-mode scope"));
}
