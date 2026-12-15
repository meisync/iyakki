//! The `rag` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::apps_port::RagPort;
use iyakki_shared::rag_ext::ExternalRag;
use iyakki_shared::settings::ExtEntry;

fn backend(id: &str) -> ExtEntry {
    ExtEntry { enabled: true, backend: ExternalRag::Http { id: id.into(), url: "http://rag.corp/search".into(), key_ref: None } }
}

#[test]
fn the_sliders_step_through_the_settings_port_and_each_change_is_audited() {
    let p = FakeB::new(true, temp_dir("b-rag-steps"));
    let mut a = app_on("b-rag-steps-app", Tab::Rag);
    let top = p.settings_get().rag.top_k;
    a.handle_rag(&Key::Char(']'), &p);
    assert_eq!(p.settings_get().rag.top_k, top + 1);
    a.handle_rag(&Key::Char('['), &p);
    assert_eq!(p.settings_get().rag.top_k, top);
    let chunk = p.settings_get().rag.chunk_max;
    a.handle_rag(&Key::Char('='), &p);
    assert_eq!(p.settings_get().rag.chunk_max, (chunk + 100).min(4000));
    assert_eq!(p.audited().len(), 3);
    assert!(p.audited().iter().all(|(a, _)| a == "settings.rag"));
    p.busy.store(true, Ordering::SeqCst);
    a.handle_rag(&Key::Char(']'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("busy")));
    assert_eq!(p.audited().len(), 3, "a change that did not happen is not audited");
}

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing_but_may_reindex_their_own() {
    let p = FakeB::new(false, temp_dir("b-rag-user"));
    let mut a = app_on("b-rag-user-app", Tab::Rag);
    let top = p.settings_get().rag.top_k;
    a.handle_rag(&Key::Char(']'), &p);
    a.handle_rag(&Key::Char('u'), &p);
    assert_eq!(p.settings_get().rag.top_k, top);
    assert!(p.audited().iter().filter(|(a, _)| a == "settings.denied").count() == 2);
    assert_eq!(SettingsApp::own_namespaces(&p), vec!["user/amy".to_string()]);
    a.handle_rag(&Key::Char('r'), &p);
    assert!(a.is_busy(), "re-embedding runs as a job");
    super::finish_jobs(&mut a);
}

#[test]
fn an_external_backend_is_listed_switched_and_tested_on_a_worker_through_the_port() {
    let p = FakeB::new(true, temp_dir("b-rag-ext"));
    p.settings_update(&mut |s| s.put_external(backend("corp"))).unwrap();
    let mut a = app_on("b-rag-ext-app", Tab::Rag);
    a.handle_rag(&Key::Char('x'), &p);
    assert!(!p.settings_get().external_rag[0].enabled);
    a.handle_rag(&Key::Char('d'), &p);
    assert!(matches!(a.modal, Some(Modal::Confirm(ConfirmKind::External(_), _))), "removing asks first");
    a.modal = None;
    *p.backend_answer.lock().unwrap() = Err("401 unauthorised".into());
    a.handle_rag(&Key::Char('t'), &p);
    assert!(a.is_busy());
    super::finish_jobs(&mut a);
    assert_eq!(*p.backend_tests.lock().unwrap(), vec!["corp".to_string()]);
}

#[test]
fn indexing_goes_to_the_persons_own_folder_or_the_shared_one_for_an_administrator() {
    let p = FakeB::new(false, temp_dir("b-rag-ingest"));
    std::fs::create_dir_all(p.dir.join("docs/amy")).unwrap();
    std::fs::write(p.dir.join("docs/amy/a.md"), "The registry address is 10.0.0.9.").unwrap();
    let mut a = app_on("b-rag-ingest-app", Tab::Rag);
    a.handle_rag(&Key::Char('i'), &p);
    assert!(a.is_busy());
    super::finish_jobs(&mut a);
    let kb = p.kb();
    assert!(kb.namespaces().iter().any(|n| n == "user/amy"), "{:?}", kb.namespaces());
}

#[test]
fn the_page_draws_for_both_kinds_of_person_with_a_backend_and_a_background_reindex_at_five_sizes() {
    let p = FakeB::new(true, temp_dir("b-rag-draw"));
    p.settings_update(&mut |s| s.put_external(backend("corp"))).unwrap();
    let mut a = app_on("b-rag-draw-app", Tab::Rag);
    for admin in [true, false] {
        p.admin.store(admin, Ordering::SeqCst);
        for reindexing in [false, true] {
            p.reindexing.store(reindexing, Ordering::SeqCst);
            for (w, h) in SIZES {
                let (mut g, r) = blank(w, h);
                a.render_rag(&mut g, r, 1.0, &p);
            }
        }
    }
}
