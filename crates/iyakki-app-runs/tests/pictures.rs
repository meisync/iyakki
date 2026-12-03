//! Pictures of the SDK app and of the older tile with the same data at the same sizes, for comparing by eye (parity is a person's look, not a pixel
//! match: the SDK app draws with the Look's colours and the skin's tokens, the older tile with its own fixed ones).
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-runs --test pictures -- --ignored` writes `new-<screen>-<size>.png` and `old-<screen>-<size>.png`.

mod common;
use common::{seeded, OldOverMem};

use iyakki_app_runs::{RunsApp, ID};
use iyakki_tile_abi::{Event, Op as OldOp};
use iyakki_tile_runs::RunsTile;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::{Face, Gfx};
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

/// The older tile's display list as pixels (rectangles, rounded rectangles and text are all it draws).
fn paint_old(tile: &RunsTile<OldOverMem>, w: u32, h: u32) -> Gfx {
    let mut g = Gfx::new(w, h);
    for o in tile.frame().ops {
        match o {
            OldOp::Rect { r, color } => g.rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, [color.0, color.1, color.2, color.3]),
            OldOp::RoundRect { r, radius, color } => g.rrect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, radius as f32, [color.0, color.1, color.2, color.3]),
            OldOp::Text { x, y, size, color, text, .. } => {
                g.text(x as f32, y as f32, size as f32, [color.0, color.1, color.2, color.3], &text, Face::Sans);
            }
            _ => {}
        }
    }
    g
}

fn shot(host: &mut Host<RunsApp>, w: u32, h: u32) -> Gfx {
    let mut g = Gfx::new(w, h);
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
    g
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h) in SIZES {
        for screen in ["list", "run"] {
            let mut host = Host::new(RunsApp::new(Box::new(seeded())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
            let mut tile = RunsTile::new(OldOverMem(seeded()));
            tile.event(&Event::Resize { w: w as i32, h: h as i32, scale_pct: 100 });
            if screen == "run" {
                host.event(&UiEvent::Action(100 + 8));
                tile.event(&Event::Hit { id: 100 });
            }
            shot(&mut host, w, h).save_png(&out.join(format!("new-{screen}-{name}.png"))).unwrap();
            paint_old(&tile, w, h).save_png(&out.join(format!("old-{screen}-{name}.png"))).unwrap();
        }
    }
    // the new one at the largest text size on a phone, where the header gives up what does not fit
    let mut host = Host::new(RunsApp::new(Box::new(seeded())), Look::default(), Arrangement::single(360, 740), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.event(&UiEvent::Action(100 + 8));
    host.text_scale = 3.0;
    shot(&mut host, 360, 740).save_png(&out.join("new-run-phone-text3x.png")).unwrap();
}
