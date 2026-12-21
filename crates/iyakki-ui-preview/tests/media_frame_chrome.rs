// SPDX-License-Identifier: Apache-2.0
// Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

//! F-SDK-147: a media frame through the browser Canvas2D renderer (`displaylist.js`) in a REAL Chrome (headless), not under node with a stand-in canvas.
//! The `MediaView` draws a video (the in-memory player's picture, a field whose red is the picture number) into a display list, the list goes
//! as text into the page, the page's own renderer draws it, and the pixels are read back from the canvas: at the centre of the picture they
//! are the picture's colour, and five seconds on (a newer picture) they are the newer colour. Needs Chrome (`IYAKKI_CHROME` or google-chrome/chromium
//! on PATH); fails when it is missing (`require_or_skip`). Not covered: a media frame from the real player, a screen a person looks at.

use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::list::{DisplayList, ListCanvas, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::media::MemMedia;
use iyakki_ui_sdk::mediaview::MediaView;
use iyakki_ui_sdk::size::Metrics;

fn chrome() -> Option<String> {
    if let Ok(c) = std::env::var("IYAKKI_CHROME") {
        return Some(c);
    }
    for c in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"] {
        if std::process::Command::new(c).arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
            return Some(c.to_string());
        }
    }
    None
}

fn draw(v: &mut MediaView) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(500.0, 700.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(500.0, 700.0);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 500.0, 700.0));
    c.finish()
}

fn the_picture(l: &DisplayList) -> (Rect, u64, u8) {
    l.ops.iter().find_map(|o| if let Op::Image(r, i) = o { Some((*r, i.seq, i.data[0])) } else { None }).expect("the list holds the picture")
}

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><body><canvas id=c></canvas><pre id=out>pending</pre><script src="displaylist.js"></script><script src="lists.js"></script><script>
try {
  const D = window.IyakkiDisplayList, res = [];
  for (const w of LISTS) {
    const canvas = document.getElementById("c");
    D.draw(canvas, D.parse(w.text), 1);
    const px = canvas.getContext("2d").getImageData(Math.round(w.cx), Math.round(w.cy), 1, 1).data;
    res.push([px[0], px[1], px[2], px[3]]);
  }
  document.getElementById("out").textContent = "RESULT " + JSON.stringify(res) + " END";
} catch (e) { document.getElementById("out").textContent = "RESULT ERROR " + e.message + " END"; }
</script>"#;

#[test]
fn a_media_frame_is_drawn_by_the_browsers_own_renderer_in_real_chrome_and_a_newer_frame_changes_the_pixels() {
    let found = chrome();
    if !iyakki_testkit::require_or_skip("chrome", found.is_some()) {
        return;
    }
    let chrome = found.unwrap();
    let m = MemMedia::new();
    m.put_video("clips/one.avi", 10_000, 10, 64, 48);
    let mut v = MediaView::new(Box::new(m.clone()), 1200);
    v.tick();
    v.audio_mut().play_index(0);
    v.tick();
    let first = draw(&mut v);
    m.advance(5000);
    v.tick();
    let later = draw(&mut v);
    let (r1, s1, red1) = the_picture(&first);
    let (r2, s2, red2) = the_picture(&later);
    assert_ne!(red1, red2, "the two pictures differ in red ({s1} and {s2})");
    let root = iyakki_testkit::TestRoot::new("mediachrome");
    let dir = root.path().to_path_buf();
    std::fs::write(dir.join("displaylist.js"), iyakki_ui_preview::RENDERER).unwrap();
    let entry = |l: &DisplayList, r: Rect| format!("{{text: {}, cx: {}, cy: {}}}", serde_json_string(&l.to_text()), r.x + r.w / 2.0, r.y + r.h / 2.0);
    std::fs::write(dir.join("lists.js"), format!("const LISTS = [{}, {}];", entry(&first, r1), entry(&later, r2))).unwrap();
    std::fs::write(dir.join("page.html"), PAGE).unwrap();
    let profile = dir.join("profile");
    let out = std::process::Command::new(&chrome)
        .args(["--headless=new", "--no-sandbox", "--disable-gpu", "--no-first-run", "--virtual-time-budget=3000", "--allow-file-access-from-files"])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--dump-dom")
        .arg(format!("file://{}", dir.join("page.html").display()))
        .output()
        .unwrap();
    let dom = String::from_utf8_lossy(&out.stdout).to_string();
    let body = dom.split("RESULT ").nth(1).and_then(|s| s.split(" END").next()).unwrap_or_else(|| panic!("no result from Chrome: {dom} {}", String::from_utf8_lossy(&out.stderr)));
    assert!(!body.starts_with("ERROR"), "the page's renderer failed: {body}");
    let px: Vec<Vec<i32>> = body.trim_matches(|c| c == '[' || c == ']').split("],[").map(|p| p.split(',').map(|n| n.trim_matches(|c| c == '[' || c == ']').parse().unwrap()).collect()).collect();
    assert_eq!(px.len(), 2, "{body}");
    for (got, want) in px.iter().zip([[i32::from(red1), 40, 80, 255], [i32::from(red2), 40, 80, 255]]) {
        for k in 0..4 {
            assert!((got[k] - want[k]).abs() <= 2, "pixel at the picture's centre: got {got:?}, want {want:?} ({body})");
        }
    }
}

/// A JSON string literal of the text (quotes, backslashes, control characters escaped).
fn serde_json_string(s: &str) -> String {
    let mut o = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            '\r' => o += "\\r",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
