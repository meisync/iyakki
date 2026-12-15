use super::*;

fn e(id: &str, joined: &str, p: Option<Profile>) -> Entry {
    Entry { id: id.into(), fingerprint: format!("{}-aaaa-bbbb-cccc", &format!("{id}000")[..4]), joined_name: joined.into(), profile: p, me: false }
}

fn prof(name: &str, roles: &[&str]) -> Option<Profile> {
    Some(Profile::checked(name, &roles.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "").unwrap())
}

#[test]
fn labels_are_checked_for_length_control_and_direction_characters_brackets_and_fingerprint_look_alikes() {
    assert!(check_label("name", "Karthik", 40).is_ok());
    assert_eq!(check_label("name", "  Mathew  ", 40).unwrap(), "Mathew");
    assert!(check_label("name", "", 40).is_err());
    assert!(check_label("name", &"a".repeat(41), 40).is_err());
    assert!(check_label("name", "a\u{0}b", 40).is_err());
    assert!(check_label("name", "a\u{202E}b", 40).is_err());
    assert!(check_label("name", "a\u{200B}b", 40).is_err());
    assert!(check_label("name", "a[b", 40).is_err());
    assert!(check_label("name", "ab12-cd34", 40).is_err());
    assert!(check_label("name", "Facade", 40).is_ok(), "a word made of hex letters is a name");
}

#[test]
fn a_profile_keeps_at_most_four_distinct_roles_and_built_in_roles_take_their_kinds() {
    let p = Profile::checked("Vijay", &["Tester".into(), "merge and release tagger".into()], "").unwrap();
    assert_eq!(p.roles, vec!["tester", "merge and release tagger"]);
    assert!(p.takes("test") && p.takes("tag") && p.takes("integrate") && !p.takes("review"));
    assert!(p.hints().contains("as tester:"));
    assert!(Profile::checked("", &["documentation lead".into()], "").unwrap().hints().is_empty(), "a custom role has no hint and takes no kind");
    assert!(Profile::checked("x", &["tester".into(), "Tester".into()], "").is_err());
    assert!(Profile::checked("", &[], "").is_err());
    assert!(builtin("individual contributor").unwrap().kinds.len() == 5);
}

#[test]
fn labels_show_name_role_and_short_key_and_flag_a_twin() {
    let all = vec![e("aaaa", "bravo", prof("Karthik", &["code reviewer"])), e("bbbb", "charlie", None), e("cccc", "x", prof("karthik", &[]))];
    let l = label(&all, &all[1]);
    assert_eq!(l, "charlie [bbbb-aaaa]");
    let k = label(&all, &all[0]);
    assert!(k.starts_with("Karthik (code reviewer) [aaaa-aaaa]") && k.ends_with("[same name as another member]"), "{k}");
}

#[test]
fn resolve_by_name_by_role_and_refuses_unknown_and_ambiguous() {
    let all = vec![e("aaaa", "bravo", prof("Karthik", &["code reviewer"])), e("bbbb", "charlie", prof("Vijay", &["tester"])), e("cccc", "delta", prof("", &["tester"]))];
    assert_eq!(resolve(&all, "karthik").unwrap()[0].id, "aaaa");
    assert_eq!(resolve(&all, "bravo").unwrap()[0].id, "aaaa", "the joined name still works");
    assert_eq!(resolve(&all, "Tester").unwrap().len(), 2);
    assert!(resolve(&all, "nobody").unwrap_err().contains("Karthik"));
    assert!(resolve(&all, "merge and release tagger").unwrap_err().contains("no member has the role"));
    let twins = vec![e("aaaa", "x", prof("Sam", &[])), e("bbbb", "y", prof("sam", &[]))];
    assert!(resolve(&twins, "Sam").unwrap_err().contains("not clear who is meant"));
}

#[test]
fn the_table_is_saved_private_and_read_back() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::testdir::outside_project("fleetroles", "book");
    let path = dir.join("roles.json");
    let b = Book::load(path.clone());
    b.set("f1", "m1", Profile::checked("Karthik", &["code reviewer".into()], "note").unwrap()).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    let again = Book::load(path);
    assert_eq!(again.get("f1", "m1").unwrap().name, "Karthik");
    assert!(again.get("f1", "m2").is_none() && again.get("f2", "m1").is_none());
    again.clear("f1", "m1").unwrap();
    assert!(Book::load(dir.join("roles.json")).get("f1", "m1").is_none());
}
