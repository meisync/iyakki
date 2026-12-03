use super::*;












#[test]
fn window_start_with_no_messages_returns_zero() {
    let session = Session {
        id: "id".to_string(),
        owner: "owner".to_string(),
        title: "title".to_string(),
        created: 0,
        updated: 1000,
        messages: vec![],
        stamps: vec![],
        summary: "".to_string(),
    };
    let now_ms = 2000;
    let start = session.window_start(now_ms, WINDOW_DAYS, WINDOW_MESSAGES);
    assert_eq!(start, 0);
}


#[test]
fn session_meta_fields_match_expected() {
    let meta = SessionMeta {
        id: "test_id".to_string(),
        title: "test_title".to_string(),
        updated: 1234567890,
        messages: 42,
    };
    assert_eq!(meta.id, "test_id");
    assert_eq!(meta.title, "test_title");
    assert_eq!(meta.updated, 1234567890);
    assert_eq!(meta.messages, 42);
}
