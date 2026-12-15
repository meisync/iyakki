//! F-SDK-9580: the shape of the object storage door: the wire form, the shared checks and the redacted secrets.

use super::*;

fn get(label: &str, key: &str) -> ObjectReq {
    ObjectReq::Get { label: label.into(), key: key.into() }
}

#[test]
fn a_request_and_a_reply_keep_their_wire_form() {
    let r = ObjectReq::List { label: "backup".into(), prefix: "photos/".into() };
    let t = serde_json::to_string(&r).unwrap();
    assert_eq!(t, r#"{"req":"list","label":"backup","prefix":"photos/"}"#);
    assert_eq!(serde_json::from_str::<ObjectReq>(&t).unwrap(), r);
    let a = ObjectReply::Entries { bucket: "b".into(), entries: vec![ObjectEntry { name: "x".into(), is_dir: false, size: 3 }], truncated: false };
    assert_eq!(serde_json::from_str::<ObjectReply>(&serde_json::to_string(&a).unwrap()).unwrap(), a);
}

#[test]
fn the_keys_of_a_new_store_are_never_shown_by_debug_but_do_reach_the_vault_in_the_wire_form() {
    let r = ObjectReq::Save { label: "nas".into(), address: "https://nas.local/b".into(), access_key: SecretText("AKIAEXAMPLE".into()), secret_key: SecretText("wJalrSECRET".into()), region: String::new() };
    let shown = format!("{r:?}");
    assert!(!shown.contains("AKIAEXAMPLE") && !shown.contains("wJalrSECRET") && shown.contains("<hidden>"), "{shown}");
    let wire = serde_json::to_string(&r).unwrap();
    assert!(wire.contains("wJalrSECRET"), "the vault gets the real value: {wire}");
    assert_eq!(serde_json::from_str::<ObjectReq>(&wire).unwrap(), r);
}

#[test]
fn labels_and_keys_that_could_climb_out_are_refused_in_words() {
    assert!(check_object_req(&get("nas", "docs/a.txt")).is_ok());
    for bad in ["", "a/b", "../x", "with space", &"x".repeat(41)] {
        assert!(check_object_req(&get(bad, "a")).unwrap_err().contains("letters, digits"), "{bad}");
    }
    for key in ["", "/abs", "a/../b", "a/./b", "a\\b", "a\0b"] {
        assert_eq!(check_object_req(&get("nas", key)).unwrap_err(), "That path is not allowed.", "{key:?}");
    }
    assert!(check_object_req(&ObjectReq::List { label: "nas".into(), prefix: "photos/".into() }).is_ok());
    assert!(check_object_req(&ObjectReq::List { label: "nas".into(), prefix: "../".into() }).is_err());
}

#[test]
fn a_link_has_a_lifetime_and_a_file_has_a_size_limit() {
    let link = |secs| ObjectReq::Link { label: "nas".into(), key: "a".into(), secs };
    assert!(check_object_req(&link(3600)).is_ok());
    assert!(check_object_req(&link(0)).is_err() && check_object_req(&link(MAX_OBJECT_LINK_SECS + 1)).is_err());
    let put = |b: String| ObjectReq::Put { label: "nas".into(), key: "a".into(), bytes_b64: b };
    assert!(check_object_req(&put(b64_encode(b"hello"))).is_ok());
    assert!(check_object_req(&put("not base64!".into())).unwrap_err().contains("base64"));
    assert!(check_object_req(&put("A".repeat(MAX_OBJECT_BYTES * 2))).unwrap_err().contains("cannot be sent in one step"));
}

#[test]
fn saving_a_store_needs_the_address_and_both_keys() {
    let save = |a: &str, k: &str, s: &str| ObjectReq::Save { label: "nas".into(), address: a.into(), access_key: SecretText(k.into()), secret_key: SecretText(s.into()), region: String::new() };
    assert!(check_object_req(&save("https://h/b", "k", "s")).is_ok());
    for (a, k, s) in [("", "k", "s"), ("https://h/b", " ", "s"), ("https://h/b", "k", "")] {
        assert!(check_object_req(&save(a, k, s)).unwrap_err().contains("address, an access key and a secret key"));
    }
}
