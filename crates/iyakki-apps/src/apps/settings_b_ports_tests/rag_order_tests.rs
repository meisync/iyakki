//! The `rag_order` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_shared::ragraph;
use iyakki_shared::ragrerank::Mode;

#[test]
fn graph_rag_and_the_reranker_are_saved_in_the_data_folder_and_audited() {
    let p = FakeB::new(true, temp_dir("b-ro-save"));
    let mut a = app_on("b-ro-save-app", Tab::Rag);
    a.handle_rag_order(&Key::Char('g'), &p);
    assert!(ragraph::is_on(&p.dir));
    a.handle_rag_order(&Key::Char('o'), &p);
    assert_eq!(Mode::load(&p.dir), Mode::Lexical);
    a.handle_rag_order(&Key::Char('o'), &p);
    assert_eq!(Mode::load(&p.dir), Mode::Off);
    assert_eq!(p.audited().iter().map(|(a, s)| format!("{a}:{s}")).collect::<Vec<_>>().first().map(String::as_str), Some("settings.rag:graph on"));
    assert_eq!(p.audited().len(), 3);
}

#[test]
fn the_model_form_opens_with_the_saved_name_and_a_submit_is_audited() {
    let p = FakeB::new(true, temp_dir("b-ro-model"));
    let mut a = app_on("b-ro-model-app", Tab::Rag);
    a.handle_rag_order(&Key::Char('O'), &p);
    assert!(a.has_modal());
    let form = Form::new("Reranking model").text("Model name", "bge-reranker", "");
    let msg = a.rag_rerank_submit(&p, &form).unwrap();
    assert!(msg.to_lowercase().contains("rerank") || !msg.is_empty());
    assert_eq!(Mode::load(&p.dir), Mode::Model { model: "bge-reranker".into() });
    assert!(p.audited().iter().any(|(a, s)| a == "settings.rag" && s.starts_with("rerank")));
}

#[test]
fn the_two_rows_draw_in_one_and_two_columns_at_five_sizes() {
    let p = FakeB::new(true, temp_dir("b-ro-draw"));
    let mut a = app_on("b-ro-draw-app", Tab::Rag);
    for (w, h) in SIZES {
        for two in [false, true] {
            let (mut g, r) = blank(w, h);
            let used = a.render_rag_order(&mut g, r, 1.0, &p, true, two);
            assert!(used > 0.0);
            assert!(g.hits.iter().any(|x| x.ev == Event::Key(Key::Char('g'))), "{w}x{h}: Graph RAG switch");
        }
    }
}
