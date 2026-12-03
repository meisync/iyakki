//! Pictures of the SDK app and of the older tile with the same data at the same sizes, for comparing by eye (parity is a person's look, not a pixel match:
//! the SDK app draws with the Look's colours and the skin's tokens, the older tile with its own fixed ones).
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-runlog --test pictures -- --ignored` writes `new-<screen>-<size>.png` and `old-<screen>-<size>.png`.

mod common;
use common::{seed_runs, seeded_jobs, OldOverMem};

use iyakki_app_runlog::{RunLogApp, ID};
use iyakki_tile_runlog::jobs::{ev_log, TAB_JOBS};
use iyakki_tile_runlog::RunsTile;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::runlog::MemRunLog;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::{Event, Key, R};

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

fn shot_new(host: &mut Host<RunLogApp>, w: u32, h: u32) -> Gfx {
    let mut g = Gfx::new(w, h);
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
    g
}

fn shot_old(tile: &mut RunsTile, port: &OldOverMem, w: u32, h: u32) -> Gfx {
    let mut g = Gfx::new(w, h);
    g.clear([14, 16, 24, 255]);
    tile.render(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0, port, 0);
    g
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h) in SIZES {
        for screen in ["runs", "tampered", "delete", "jobs", "job-log"] {
            let (a, b) = (MemRunLog::new(), MemRunLog::new());
            for m in [&a, &b] {
                seed_runs(m);
                seeded_jobs(m);
            }
            let port = OldOverMem::new(a);
            let mut old = RunsTile::new(&port);
            let mut new = Host::new(RunLogApp::new(Box::new(b)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
            // runs are newest first: the third is the one with the broken record
            let steps_new: Vec<UiEvent> = match screen {
                "tampered" => vec![UiEvent::Key(UiKey::Down), UiEvent::Key(UiKey::Down), UiEvent::Key(UiKey::Enter)],
                "delete" => vec![UiEvent::Key(UiKey::Enter), UiEvent::Key(UiKey::Char('d'))],
                "jobs" => vec![UiEvent::Key(UiKey::Char('j'))],
                "job-log" => vec![UiEvent::Key(UiKey::Char('j')), UiEvent::Action(11)],
                _ => vec![],
            };
            for e in &steps_new {
                new.event(e);
            }
            let steps_old: Vec<Event> = match screen {
                "tampered" => vec![Event::Key(Key::Down), Event::Key(Key::Down)],
                "delete" => vec![Event::Key(Key::Char('d'))],
                "jobs" => vec![Event::Tab(TAB_JOBS)],
                "job-log" => vec![Event::Tab(TAB_JOBS), ev_log(0)],
                _ => vec![],
            };
            for e in &steps_old {
                old.handle(e, &port);
            }
            shot_new(&mut new, w, h).save_png(&out.join(format!("new-{screen}-{name}.png"))).unwrap();
            shot_old(&mut old, &port, w, h).save_png(&out.join(format!("old-{screen}-{name}.png"))).unwrap();
        }
    }
    // the new one at the largest text size on a phone
    let b = MemRunLog::new();
    seed_runs(&b);
    seeded_jobs(&b);
    let mut host = Host::new(RunLogApp::new(Box::new(b)), Look::default(), Arrangement::single(360, 740), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.text_scale = 3.0;
    shot_new(&mut host, 360, 740).save_png(&out.join("new-runs-phone-text3x.png")).unwrap();
    host.event(&UiEvent::Key(UiKey::Enter));
    shot_new(&mut host, 360, 740).save_png(&out.join("new-run-phone-text3x.png")).unwrap();
}
