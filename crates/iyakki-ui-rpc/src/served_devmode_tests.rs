//! Unit tests of the developer-mode wire forms and of the vouching of its calls.

use super::*;
use iyakki_shared::devmode::input::InputEv;

#[test]
fn every_kind_of_input_goes_over_as_plain_data_and_comes_back_the_same() {
    for e in [InputEv::Tap(-3, 40), InputEv::Swipe(1, 2, 3, 4, 500), InputEv::Key("Ctrl+c".into()), InputEv::Text("ä b".into())] {
        let w = input_to_wire(&e);
        assert!(w.is_object());
        assert_eq!(input_from_wire(&w), Some(e));
    }
}

#[test]
fn a_wire_form_that_is_not_an_input_is_dropped() {
    for v in [json!({}), json!({"k": "tap"}), json!({"k": "tap", "a": [1]}), json!({"k": "tap", "a": ["1", 2]}), json!({"k": "key", "v": 3}), json!({"k": "wipe", "a": [1, 2]}), json!({"k": "swipe", "a": [1, 2, 3, 4, -5]}), json!("key")] {
        assert_eq!(input_from_wire(&v), None, "{v}");
    }
}

#[test]
fn the_four_answers_that_need_a_right_are_vouched_by_the_core_and_held_to_the_signed_in_account() {
    for m in ["extend", "shell_approve", "shell_auto_on", "shell_deny"] {
        let r = crate::served_auth::RULES.iter().find(|r| r.iface == "DevModeFacet" && r.method == m).unwrap_or_else(|| panic!("{m} has no rule"));
        assert_eq!(r.user, Some(0), "{m}: the first argument names the account");
        assert!(matches!(r.claims, [crate::served_auth::Claim::Policy(1)]), "{m}: the policy is the core's reading");
    }
}

#[test]
fn a_call_the_object_does_not_have_is_refused_by_name() {
    struct Nothing;
    impl DevModeFacet for Nothing {}
    let host = crate::Host::new();
    let reg = Registry { host: &host, conn: 1 };
    let obj = DevModeObj { facet: Arc::new(Nothing), data: PathBuf::new() };
    assert_eq!(obj.serve(&reg, "pair_with_anything", json!([])), Err("DevModeFacet has no call pair_with_anything".to_string()));
    assert_eq!(obj.serve(&reg, "is_on", json!([])), Ok(json!(false)), "the defaults of the trait are the quiet answers");
}

#[test]
fn the_sender_of_an_input_crosses_as_plain_text_and_a_missing_or_odd_one_reads_empty() {
    let mut w = input_to_wire(&InputEv::Key("Enter".into()));
    assert_eq!(sender_of_wire(&w), "", "an old core sends no name: the person's own press behaviour (nothing answered)");
    w["from"] = json!("laptop");
    assert_eq!(sender_of_wire(&w), "laptop");
    for odd in [json!(5), json!(null), json!(["a"]), json!("a\nb"), json!("x".repeat(300))] {
        w["from"] = odd;
        assert_eq!(sender_of_wire(&w), "", "{w}");
    }
}
