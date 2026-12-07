//! F-SDK-8401: the step pictures read for the Pictures page: only `.png` files, only what can be read and decoded, each shrunk to the size limit, at most six.

use super::*;
use iyakki_shared::qaimage::Image;

fn png(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
    Image::blank(w, h, c).to_png()
}

#[test]
fn a_png_file_of_the_step_becomes_a_picture_named_by_its_file_and_a_file_that_is_not_a_png_or_cannot_be_read_is_left_out() {
    let files = |p: &str| -> Result<Vec<u8>, String> {
        match p {
            "/run/x/login.png" => Ok(png(4, 2, [10, 20, 30, 255])),
            "/run/x/broken.png" => Ok(b"not a picture".to_vec()),
            _ => Err("no such file".into()),
        }
    };
    let paths = vec!["/run/x/login.png".to_string(), "/run/x/broken.png".to_string(), "/run/x/gone.png".to_string(), "/run/x/notes.txt".to_string()];
    let v = shots_of(&paths, &files);
    assert_eq!(v.len(), 1, "{:?}", v.iter().map(|s| &s.name).collect::<Vec<_>>());
    assert_eq!((v[0].name.as_str(), v[0].width, v[0].height, v[0].rgba.len()), ("login.png", 4, 2, 32));
    assert_eq!(&v[0].rgba[..4], &[10, 20, 30, 255]);
}

#[test]
fn a_large_picture_is_shrunk_to_the_long_side_limit_by_averaging_and_at_most_six_are_handed_over() {
    let big = |_: &str| -> Result<Vec<u8>, String> { Ok(png(1280, 800, [100, 100, 100, 255])) };
    let paths: Vec<String> = (0..9).map(|i| format!("/r/{i}.png")).collect();
    let v = shots_of(&paths, &big);
    assert_eq!(v.len(), MAX_SHOTS);
    assert!(v.iter().all(|s| s.width.max(s.height) <= MAX_SIDE && s.rgba.len() == s.width as usize * s.height as usize * 4));
    assert_eq!((v[0].width, v[0].height), (426, 266), "a whole factor of 3");
    assert_eq!(&v[0].rgba[..4], &[100, 100, 100, 255], "an average of equal pixels is the pixel");
}

// ---- F-SDK-9601: the live picture of a run's browser session

fn session(preview: Option<&str>) -> iyakki_flow::host::BrowserSessionInfo {
    iyakki_flow::host::BrowserSessionInfo { run_id: "run1".into(), hosts: vec![], profile: String::new(), actions: 3, started_ms: 0, url: "https://shop.example/cart".into(), preview: preview.map(str::to_string), engine: "full".into() }
}

#[test]
fn the_live_picture_is_the_sessions_newest_frame_named_by_the_address_it_is_on() {
    let files = |p: &str| -> Result<Vec<u8>, String> { if p == "/run/live/frame.png" { Ok(png(8, 4, [1, 2, 3, 255])) } else { Err("no such file".into()) } };
    let v = live_shot(&session(Some("/run/live/frame.png")), &files);
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].name.as_str(), v[0].width, v[0].height), ("https://shop.example/cart", 8, 4));
    assert_eq!(&v[0].rgba[..4], &[1, 2, 3, 255]);
}

#[test]
fn a_session_with_no_frame_a_frame_that_cannot_be_read_or_is_not_a_png_gives_none() {
    let files = |p: &str| -> Result<Vec<u8>, String> { if p == "/run/live/frame.png" { Ok(b"nope".to_vec()) } else { Err("gone".into()) } };
    assert!(live_shot(&session(None), &files).is_empty(), "no frame yet");
    assert!(live_shot(&session(Some("/run/live/missing.png")), &files).is_empty(), "cannot be read");
    assert!(live_shot(&session(Some("/run/live/frame.png")), &files).is_empty(), "not a picture");
    assert!(live_shot(&session(Some("/run/live/frame.jpg")), &files).is_empty(), "only a png is read");
}
