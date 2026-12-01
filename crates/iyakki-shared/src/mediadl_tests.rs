use super::*;

#[test]
fn test_ext_of_url_with_query() {
    let url = "https://example.com/file.mp3?param=value";
    let result = ext_of_url(url);
    assert_eq!(result, Some("mp3".to_string()));
}

#[test]
fn test_ext_of_url_with_fragment() {
    let url = "https://example.com/file.mp3#section";
    let result = ext_of_url(url);
    assert_eq!(result, Some("mp3".to_string()));
}

#[test]
fn test_ext_of_url_no_extension() {
    let url = "https://example.com/file";
    let result = ext_of_url(url);
    assert_eq!(result, None);
}

#[test]
fn test_ext_of_url_empty_extension() {
    let url = "https://example.com/file.";
    let result = ext_of_url(url);
    assert_eq!(result, None);
}

#[test]
fn test_ext_of_url_long_extension() {
    let url = "https://example.com/file.extention";
    let result = ext_of_url(url);
    assert_eq!(result, None);
}

#[test]
fn test_ext_from_type_audio_mpeg() {
    let ct = "audio/mpeg";
    let result = ext_from_type(ct);
    assert_eq!(result, Some("mp3"));
}

#[test]
fn test_ext_from_type_video_mp4() {
    let ct = "video/mp4";
    let result = ext_from_type(ct);
    assert_eq!(result, Some("mp4"));
}

#[test]
fn test_ext_from_type_image_png() {
    let ct = "image/png";
    let result = ext_from_type(ct);
    assert_eq!(result, Some("png"));
}

#[test]
fn test_ext_from_type_unknown() {
    let ct = "application/pdf";
    let result = ext_from_type(ct);
    assert_eq!(result, None);
}

#[test]
fn test_kind_of_ext_video() {
    let ext = "mp4";
    let result = kind_of_ext(ext);
    assert_eq!(result, Some(ItemKind::Video));
}

#[test]
fn test_kind_of_ext_image() {
    let ext = "jpg";
    let result = kind_of_ext(ext);
    assert_eq!(result, Some(ItemKind::Image));
}

#[test]
fn test_kind_of_ext_audio() {
    let ext = "mp3";
    let result = kind_of_ext(ext);
    assert_eq!(result, Some(ItemKind::Song));
}

#[test]
fn test_split_words_comma() {
    let text = "one,two,three";
    let result = split_words(text);
    assert_eq!(result, vec!["one".to_string(), "two".to_string(), "three".to_string()]);
}

#[test]
fn test_split_words_newline() {
    let text = "one\ntwo\nthree";
    let result = split_words(text);
    assert_eq!(result, vec!["one".to_string(), "two".to_string(), "three".to_string()]);
}
