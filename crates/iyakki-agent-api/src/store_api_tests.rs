use super::*;

#[test]
fn the_store_unavailable_text_says_there_is_no_store() {
    assert_eq!(UNAVAILABLE_STORE, "unavailable: this core has no store");
}

#[test]
fn an_empty_tile_take_has_nothing_to_show() {
    let t = TileTake::default();
    assert!(t.toasts.is_empty());
    assert!(t.title.is_none());
    assert!(t.notices.is_empty());
    assert!(t.requests.is_empty());
    assert!(t.audit.is_empty());
}

#[test]
fn a_tile_embed_keeps_its_id_and_kind_through_json() {
    let e = TileEmbed {
        id: 7,
        kind: "media".into(),
        target_json: "\"player\"".into(),
        text: String::new(),
        hosts: vec!["192.0.2.1".into()],
        profile: "p".into(),
        options_json: "{}".into(),
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"id\":7"));
    let back: TileEmbed = serde_json::from_str(&json).unwrap();
    assert_eq!(back, e);
}

#[test]
fn an_empty_tile_embed_data_has_no_progress() {
    let d = TileEmbedData::default();
    assert_eq!(d.heading, "");
    assert!(d.lines.is_empty());
    assert!(d.progress.is_none());
}

#[test]
fn a_tile_embed_progress_is_written_as_a_pair() {
    let d = TileEmbedData { heading: "Song".into(), lines: vec!["Artist".into()], progress: Some((3, 10)) };
    let json = serde_json::to_string(&d).unwrap();
    assert!(json.contains("\"progress\":[3,10]"));
    let back: TileEmbedData = serde_json::from_str(&json).unwrap();
    assert_eq!(back, d);
}
