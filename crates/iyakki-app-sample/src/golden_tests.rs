//! Golden frames of SAMPLE at three sizes: the empty list and the list with one note, drawn by the real SDK host.
//! A frame that changes fails; run once with `IYAKKI_GOLDEN_WRITE=1` to write the files, then read the diff.

use std::path::Path;

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn host(w: u32, h: u32) -> Host<SampleApp> {
    Host::new(SampleApp::new(), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops
        .iter()
        .find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None })
        .unwrap_or_else(|| panic!("no control named {name}"))
}

/// Compares a frame with its golden file. A missing file fails unless `IYAKKI_GOLDEN_WRITE=1` writes it.
fn check(name: &str, got: &str) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&file).unwrap_or_else(|_| panic!("no golden {}: run once with IYAKKI_GOLDEN_WRITE=1", file.display()));
    assert_eq!(got, want, "the frame {name} changed; if you meant it, run with IYAKKI_GOLDEN_WRITE=1 and read the diff");
}

#[test]
fn the_frames_match_their_golden_files() {
    for (size, w, h) in SIZES {
        let mut host = host(w, h);
        check(&format!("empty-{size}"), &host.record().to_text());
        let l = host.record();
        let (x, y) = center_of(&l, "New note");
        host.mouse(x, y, Phase::Down, 0);
        host.mouse(x, y, Phase::Up, 60);
        for c in "buy milk".chars() {
            host.event(&UiEvent::Key(UiKey::Char(c)));
        }
        host.event(&UiEvent::Key(UiKey::Enter));
        check(&format!("one-note-{size}"), &host.record().to_text());
    }
}
