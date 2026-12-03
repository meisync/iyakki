//! Settings -> Models, external search backends: the form that adds or edits one (the type, the name, the URL, the collection and
//! whether a credential is kept). Pure form building; the stored backends and the vault are not touched.

use super::*;
use iyakki_shared::rag_ext::ExternalRag;
use iyakki_shared::settings::ExtEntry;

fn entry(backend: ExternalRag) -> ExtEntry {
    ExtEntry { enabled: true, backend }
}

#[test]
fn a_new_external_backend_form_starts_empty_on_qdrant() {
    let f = SettingsApp::external_form(None);
    assert_eq!(f.title, "Add external RAG");
    assert_eq!(f.fields.len(), 5);
    assert_eq!(f.choice_idx(1), 0);
    assert_eq!(f.value(0), "");
    assert_eq!(f.value(2), "");
    assert_eq!(f.value(3), "");
}

#[test]
fn editing_a_qdrant_backend_fills_its_name_url_and_collection() {
    let e = entry(ExternalRag::Qdrant { id: "team-qdrant".into(), url: "http://192.0.2.1:6333".into(), collection: "docs".into(), key_ref: None });
    let f = SettingsApp::external_form(Some(&e));
    assert_eq!(f.title, "Edit external RAG");
    assert_eq!(f.choice_idx(1), 0);
    assert_eq!(f.value(0), "team-qdrant");
    assert_eq!(f.value(2), "http://192.0.2.1:6333");
    assert_eq!(f.value(3), "docs");
}

#[test]
fn editing_a_chroma_backend_selects_the_second_type_and_keeps_its_collection() {
    let e = entry(ExternalRag::Chroma { id: "notes".into(), url: "http://192.0.2.1:8000".into(), tenant: "default_tenant".into(), database: "default_database".into(), collection: "notes-v2".into(), token_ref: Some("chroma-token".into()) });
    let f = SettingsApp::external_form(Some(&e));
    assert_eq!(f.choice_idx(1), 1);
    assert_eq!(f.value(0), "notes");
    assert_eq!(f.value(3), "notes-v2");
}

#[test]
fn editing_an_http_search_endpoint_selects_the_third_type_and_has_no_collection() {
    let e = entry(ExternalRag::Http { id: "corp-search".into(), url: "https://192.0.2.1/api".into(), key_ref: Some("corp-key".into()) });
    let f = SettingsApp::external_form(Some(&e));
    assert_eq!(f.choice_idx(1), 2);
    assert_eq!(f.value(0), "corp-search");
    assert_eq!(f.value(2), "https://192.0.2.1/api");
    assert_eq!(f.value(3), "");
}
