//! F-NET-40: the real core's phone is the phone of the person on the screen. Written before `AgentCore::phone` served it (red: the default `NoPhone`).

use std::sync::{Arc, Mutex};

use super::*;

fn dir(tag: &str) -> PathBuf {
    let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-phonefacet-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn add(p: &dyn Phone, name: &str, number: &str) -> Result<(), String> {
    p.allow_add(name, number, NumberKind::Family, &Approval::answered_yes(Action::AllowAdd { name: name.into(), number: number.into(), kind: NumberKind::Family }, false))
}

fn who_is(name: &Arc<Mutex<Option<String>>>) -> Who {
    let n = name.clone();
    Arc::new(move || n.lock().unwrap().clone())
}

#[test]
fn each_person_has_their_own_list_and_nobody_signed_in_has_none() {
    let d = dir("lists");
    let name = Arc::new(Mutex::new(Some("anna".to_string())));
    let p = PersonPhone::with_who(&d, who_is(&name));
    add(&p, "Mum", "+15550100").unwrap();
    assert_eq!(p.allowed().len(), 1);
    *name.lock().unwrap() = Some("ben".into());
    assert!(p.allowed().is_empty(), "ben does not see anna's numbers");
    add(&p, "Dad", "+15550200").unwrap();
    assert_eq!(p.allowed()[0].number, "+15550200");
    *name.lock().unwrap() = Some("anna".into());
    assert_eq!(p.allowed()[0].number, "+15550100", "anna's list is still hers");
    *name.lock().unwrap() = None;
    assert!(p.allowed().is_empty() && p.flow_approvals().is_empty() && p.status().phone.is_none());
    let e = add(&p, "X", "+15550300").unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_same_person_through_the_facet_and_the_chat_tools_is_one_phone() {
    let d = dir("shared");
    let name = Arc::new(Mutex::new(Some("anna".to_string())));
    let p = PersonPhone::with_who(&d, who_is(&name));
    add(&p, "Mum", "+15550100").unwrap();
    assert_eq!(crate::phonetools::phone_for("anna", &d).allowed().len(), 1, "what the screen added, the chat sees");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_person_with_no_phone_chosen_gets_the_honest_sentence_and_never_the_no_phone_link_one() {
    let d = dir("honest");
    let name = Arc::new(Mutex::new(Some("anna".to_string())));
    let p = PersonPhone::with_who(&d, who_is(&name));
    for e in [p.messages(5).unwrap_err(), p.calls().unwrap_err(), p.choose_phone("Pixel").unwrap_err()] {
        assert!(!e.contains("no phone link"), "{e}");
    }
    let _ = std::fs::remove_dir_all(d);
}
