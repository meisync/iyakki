use super::*;

#[test]
fn test_is_chat_model() {
    assert!(is_chat_model("meta/llama3-8b"));
    assert!(is_chat_model("nvidia/llama3-8b"));
    assert!(!is_chat_model("nvidia/clip-vit-base-patch32"));
    assert!(!is_chat_model("nvidia/embed-english"));
    assert!(!is_chat_model("nvidia/retriev-english"));
}

#[test]
fn test_chat_listing() {
    let ids = vec![
        "nvidia/llama3-8b".to_string(),
        "nvidia/clip-vit-base-patch32".to_string(),
        "meta/llama3-8b".to_string(),
        "nvidia/embed-english".to_string(),
    ];
    let result = chat_listing(ids);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0], "nvidia/llama3-8b");
    assert_eq!(result[1], "meta/llama3-8b");
}


#[test]
fn test_is_rate_limited() {
    let e1 = "HTTP 429 Too Many Requests";
    let e2 = "HTTP 404 Not Found";
    assert!(is_rate_limited(e1));
    assert!(!is_rate_limited(e2));
}

#[test]
fn test_key_hash() {
    let key = "test-key";
    let hash = key_hash(key);
    assert_eq!(hash.len(), 16);
    assert_eq!(hash, key_hash(key));
}

#[test]
fn test_entry() {
    let hash = "abcdef12";
    let provider = "nvidia";
    let model = "llama3-8b";
    let entry = entry(hash, provider, model);
    assert_eq!(entry, "abcdef12|nvidia|llama3-8b");
}

#[test]
fn test_hidden_empty() {
    let dir = Path::new("/home/pat");
    let hidden = hidden(dir, "hash", "nvidia", 0);
    assert_eq!(hidden.len(), 0);
}


#[test]
fn test_note_remove() {
    let dir = Path::new("/home/pat");
    let hash = key_hash("test-key");
    note(dir, &hash, "nvidia", "llama3-8b", false, 0);
    note(dir, &hash, "nvidia", "llama3-8b", true, 0);
    let hidden = hidden(dir, &hash, "nvidia", 0);
    assert_eq!(hidden.len(), 0);
}


#[test]
fn test_note_remove_old() {
    let dir = Path::new("/home/pat");
    let hash = key_hash("test-key");
    note(dir, &hash, "nvidia", "llama3-8b", false, 0);
    let hidden = hidden(dir, &hash, "nvidia", TTL_MS + 1);
    assert_eq!(hidden.len(), 0);
}

#[test]
fn test_report_words() {
    let report = Report {
        usable: vec!["a".to_string()],
        unavailable: vec!["b".to_string()],
        failed: vec![("c".to_string(), "d".to_string())],
        rate_limited: false,
        skipped: 0,
    };
    let words = report.words();
    assert!(words.contains("Checked 3 models"));
    assert!(words.contains("1 work with your key"));
    assert!(words.contains("1 are not available to your key"));
    assert!(words.contains("1 could not be checked"));
}

#[test]
fn test_report_words_rate_limited() {
    let report = Report {
        usable: vec![],
        unavailable: vec![],
        failed: vec![],
        rate_limited: true,
        skipped: 5,
    };
    let words = report.words();
    assert!(words.contains("NVIDIA said you are sending too many requests"));
    assert!(words.contains("5 models were not checked"));
}

#[test]
fn test_report_words_skipped() {
    let report = Report {
        usable: vec![],
        unavailable: vec![],
        failed: vec![],
        rate_limited: false,
        skipped: 3,
    };
    let words = report.words();
    assert!(words.contains("3 more models were not checked"));
}
