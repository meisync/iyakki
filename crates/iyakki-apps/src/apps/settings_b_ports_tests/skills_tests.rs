//! The `skills` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_shared::skills::Scope;

const MD: &str = "---\nname: meeting-notes\ndescription: Summarise a meeting\ntriggers: meeting, notes\n---\nList decisions first.\n";

fn page(tag: &str) -> SettingsApp {
    app_on(tag, Tab::Skills)
}

#[test]
fn a_personal_skill_is_added_listed_and_audited() {
    let p = FakeB::new(false, temp_dir("b-sk-add"));
    let mut a = page("b-sk-add-app");
    assert_eq!(a.add_skill(&p, MD, false).unwrap(), "Saved mine skill `meeting-notes`.");
    let l = p.skills_list_for_test();
    assert_eq!((l.len(), l[0].body.as_str(), l[0].triggers.len()), (1, "List decisions first.", 2));
    assert_eq!(p.audited(), vec![("skills.add".to_string(), "mine:meeting-notes".to_string())]);
}

#[test]
fn shared_skills_need_the_permission_and_the_refusal_is_audited() {
    let p = FakeB::new(false, temp_dir("b-sk-shared"));
    p.manage_skills.store(false, Ordering::SeqCst);
    let mut a = page("b-sk-shared-app");
    assert_eq!(a.add_skill(&p, MD, true).unwrap_err(), "You may not edit the shared skills.");
    assert_eq!(p.audited(), vec![("settings.denied".to_string(), "skills.shared".to_string())]);
    p.manage_skills.store(true, Ordering::SeqCst);
    assert!(a.add_skill(&p, MD, true).unwrap().contains("shared skill"));
}

#[test]
fn a_refusal_of_the_skill_store_comes_back_as_words() {
    let p = FakeB::new(true, temp_dir("b-sk-bad"));
    let mut a = page("b-sk-bad-app");
    assert!(a.add_skill(&p, "no front matter", false).is_err());
    assert!(p.audited().is_empty());
}

#[test]
fn a_file_is_read_only_from_where_the_person_may_read() {
    let p = FakeB::new(false, temp_dir("b-sk-file"));
    p.files.lock().unwrap().insert("/home/amy/tone.md".into(), MD.replace("meeting-notes", "tone"));
    let md = SettingsApp::read_skill_file(&p, " /home/amy/tone.md ").unwrap();
    assert!(md.contains("name: tone"));
    assert!(SettingsApp::read_skill_file(&p, "/etc/passwd").is_err());
}

#[test]
fn deleting_a_shared_skill_asks_only_when_allowed_and_a_user_is_told_why_not() {
    let p = FakeB::new(true, temp_dir("b-sk-del"));
    let mut a = page("b-sk-del-app");
    a.add_skill(&p, MD, true).unwrap();
    p.manage_skills.store(false, Ordering::SeqCst);
    a.handle_skills(&Key::Char('d'), &p);
    assert!(!a.has_modal());
    assert!(failed(&a).is_some_and(|m| m.contains("Only operators and administrators")));
    p.manage_skills.store(true, Ordering::SeqCst);
    a.handle_skills(&Key::Char('d'), &p);
    assert!(a.has_modal(), "deleting asks first");
}

#[test]
fn the_page_draws_empty_and_with_a_skill_at_five_sizes() {
    let p = FakeB::new(true, temp_dir("b-sk-draw"));
    let mut a = page("b-sk-draw-app");
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_skills(&mut g, r, 1.0, &p);
    }
    a.add_skill(&p, MD, false).unwrap();
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_skills(&mut g, r, 1.0, &p);
    }
    let _ = Scope::Shared;
}
