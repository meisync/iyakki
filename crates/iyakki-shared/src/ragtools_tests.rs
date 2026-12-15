use super::*;
use std::fs;
use std::path::Path;

#[test]
fn test_prompt_rule_contains_expected_text() {
    assert!(PROMPT_RULE.contains("DOCUMENT RETRIEVAL"));
    assert!(PROMPT_RULE.contains("rag_collections"));
    assert!(PROMPT_RULE.contains("rag_search"));
    assert!(PROMPT_RULE.contains("rag_read"));
    assert!(PROMPT_RULE.contains("rag_research"));
    assert!(PROMPT_RULE.contains("rag_sources_add_folder"));
    assert!(PROMPT_RULE.contains("rag_rerank_status"));
    assert!(PROMPT_RULE.contains("rag_graph_status"));
    assert!(PROMPT_RULE.contains("rag_add_page"));
}

#[test]
fn test_store_version_is_correct() {
    assert_eq!(STORE_VERSION, 1);
}

#[test]
fn test_keep_runs_is_correct() {
    assert_eq!(KEEP_RUNS, 20);
}

#[test]
fn test_store_file_default_version() {
    let f = StoreFile::default();
    assert_eq!(f.version, 0);
    assert!(f.runs.is_empty());
}

#[test]
fn test_ledger_store_open_valid_user() {
    let dir = Path::new("/home/pat");
    let store = LedgerStore::open(dir, "test-user_123");
    assert_eq!(store.path, Path::new("/home/pat/rag-research-test-user_123.json"));
}

#[test]
fn test_ledger_store_open_invalid_chars() {
    let dir = Path::new("/home/pat");
    let store = LedgerStore::open(dir, "test@user#123");
    assert_eq!(store.path, Path::new("/home/pat/rag-research-testuser123.json"));
}


#[test]
fn test_ledger_store_load_file_nonexistent() {
    let dir = Path::new("/home/pat");
    let store = LedgerStore::open(dir, "test");
    let _ = fs::remove_file(&store.path);
    let file = store.load_file();
    assert_eq!(file.version, 0);
    assert!(file.runs.is_empty());
}





