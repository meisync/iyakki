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

/// Lane s70-1 (2026-12-16): the same helper over REAL files in a real folder, read with `std::fs::read` as the core reads them.
#[test]
fn real_png_files_on_disk_become_pictures_and_a_text_file_a_broken_png_and_a_missing_file_are_left_out() {
    let dir = crate::testdir::short("shots", "real");
    let sub = dir.join("step");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("login.png"), png(6, 3, [1, 2, 3, 255])).unwrap();
    std::fs::write(sub.join("big.png"), png(1000, 500, [9, 9, 9, 255])).unwrap();
    std::fs::write(sub.join("broken.png"), b"not a picture").unwrap();
    std::fs::write(sub.join("notes.txt"), b"text").unwrap();
    let paths: Vec<String> = ["login.png", "broken.png", "gone.png", "notes.txt", "big.png"].iter().map(|n| sub.join(n).to_string_lossy().to_string()).collect();
    let v = shots_of(&paths, &|p: &str| std::fs::read(p).map_err(|e| e.to_string()));
    let names: Vec<&str> = v.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["login.png", "big.png"], "{names:?}");
    assert_eq!((v[0].width, v[0].height, &v[0].rgba[..4]), (6, 3, &[1u8, 2, 3, 255][..]));
    assert!(v[1].width <= 480 && v[1].height <= 480 && v[1].width > 0, "the big picture was shrunk: {}x{}", v[1].width, v[1].height);
    let _ = std::fs::remove_dir_all(&dir);
}

/// F-SDK-9601 (real files, 2026-12-20): the live picture of a run's browser session read from a REAL frame file in a real folder, the way the core
/// reads it. The file the engine rewrites is read again at every call (the newest frame wins); a text file named `.png`, a missing file and a
/// frame that is not a png give nothing; a big frame is shrunk. Only the browser that writes the frame is not here (the file is written by the test).
/// To remove: delete this test.
#[test]
fn the_live_picture_is_read_again_from_the_real_frame_file_at_every_call_and_a_bad_or_missing_file_gives_none() {
    iyakki_testkit::run("live-shot-real", |cx| {
        let frame = cx.root().path().join("frame.png");
        let sess = session(Some(&frame.to_string_lossy()));
        let read = |p: &str| std::fs::read(p).map_err(|e| e.to_string());
        assert!(live_shot(&sess, &read).is_empty(), "the engine has not written a frame yet");
        std::fs::write(&frame, png(8, 4, [1, 2, 3, 255])).unwrap();
        let first = live_shot(&sess, &read);
        assert_eq!((first.len(), first[0].name.as_str(), first[0].width, first[0].height), (1, "https://shop.example/cart", 8, 4));
        assert_eq!(&first[0].rgba[..4], &[1, 2, 3, 255]);
        std::fs::write(&frame, png(6, 3, [9, 8, 7, 255])).unwrap();
        let second = live_shot(&sess, &read);
        assert_eq!((second[0].width, second[0].height, &second[0].rgba[..4]), (6, 3, &[9u8, 8, 7, 255][..]), "the newer frame replaced the older");
        std::fs::write(&frame, png(1600, 900, [5, 5, 5, 255])).unwrap();
        let big = live_shot(&sess, &read);
        assert!(big[0].width.max(big[0].height) <= MAX_SIDE && big[0].width > 0, "shrunk: {}x{}", big[0].width, big[0].height);
        std::fs::write(&frame, b"half a frame").unwrap();
        assert!(live_shot(&sess, &read).is_empty(), "a frame that is cut off is no picture");
        std::fs::remove_file(&frame).unwrap();
        assert!(live_shot(&sess, &read).is_empty(), "the file is gone");
    });
}
