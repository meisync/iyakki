use super::*;

#[test]
fn status_label() {
    assert_eq!(Status::Queued.label(), "Queued");
    assert_eq!(Status::Downloading.label(), "Downloading");
    assert_eq!(Status::Succeeded.label(), "Succeeded");
    assert_eq!(Status::Failed.label(), "Failed");
    assert_eq!(Status::Cancelled.label(), "Cancelled");
}

#[test]
fn status_finished() {
    assert_eq!(Status::Queued.finished(), false);
    assert_eq!(Status::Downloading.finished(), false);
    assert_eq!(Status::Succeeded.finished(), true);
    assert_eq!(Status::Failed.finished(), true);
    assert_eq!(Status::Cancelled.finished(), true);
}


#[test]
fn request_defaults() {
    let req = Request::default();
    assert_eq!(req.url, "");
    assert_eq!(req.categories, Vec::<String>::new());
    assert_eq!(req.tags, Vec::<String>::new());
    assert_eq!(req.rating, 0);
    assert_eq!(req.folder, None);
}

#[test]
fn folder_label_root() {
    assert_eq!(folder_label("/"), "");
}

#[test]
fn folder_label_simple() {
    assert_eq!(folder_label("/home/pat"), "pat");
}

#[test]
fn folder_label_with_trailing_slash() {
    assert_eq!(folder_label("/home/pat/"), "pat");
}

#[test]
fn folder_label_nested() {
    assert_eq!(folder_label("/home/pat/Videos"), "Videos");
}

#[test]
fn folder_label_empty() {
    assert_eq!(folder_label(""), "");
}

#[test]
fn interrupt_string_constant() {
    assert_eq!(INTERRUPTED, "Interrupted: IYAKKI was restarted before it finished. Retry it.");
}

#[test]
fn status_serde_roundtrip() {
    let original = Status::Succeeded;
    let json = serde_json::to_string(&original).unwrap();
    let deserialized: Status = serde_json::from_str(&json).unwrap();
    assert_eq!(original, deserialized);
}

#[test]
fn view_serde_roundtrip() {
    let original = View {
        id: 123,
        url: "http://example.com".to_string(),
        status: Status::Downloading,
        kind: Some(ItemKind::Video),
        folder: "/home/pat/Videos".to_string(),
        auto: true,
        file: "video.mp4".to_string(),
        name: "My Video".to_string(),
        size: 1024,
        bytes: 512,
        total: 1024,
        speed: 100,
        eta_secs: Some(5),
        error: "Error".to_string(),
        note: "Note".to_string(),
        categories: vec!["cat1".to_string(), "cat2".to_string()],
        tags: vec!["tag1".to_string()],
    };
    let json = serde_json::to_string(&original).unwrap();
    let deserialized: View = serde_json::from_str(&json).unwrap();
    assert_eq!(original, deserialized);
}



