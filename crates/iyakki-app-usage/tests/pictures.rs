//! Pictures of the SDK app and of the older tile with the same data at the same sizes, for comparing by eye (parity is a person's look, not a pixel
//! match: the SDK app draws with the Look's colours and the skin's tokens, the older tile with its own fixed ones).
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-usage --test pictures -- --ignored` writes `new-<size>.png` and `old-<size>.png`. The regular
//! regression guard is the golden display lists in `tests/golden/*.txt` (`src/tests.rs`).

use iyakki_app_usage::{UsageApp, ID};
use iyakki_tile_api::{App as OldApp, TileCx};
use iyakki_tile_usage::UsageApp as OldUsage;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::usage::{demo_calls, MemUsage};
use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::R;

/// The three sizes of the SDK's own tests, and the older tile's own test size.
const SIZES: [(&str, u32, u32); 4] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720), ("old-test-1200x654", 1200, 654)];

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h) in SIZES {
        let mem = MemUsage::new("root", true, demo_calls("root"));
        let mut host = Host::new(UsageApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        let mut g = Gfx::new(w, h);
        host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
        g.save_png(&out.join(format!("new-{name}.png"))).unwrap();

        let cx = TileCx { user: "root", manage_settings: true, usage: &mem, calendar: &iyakki_tile_api::calendar::NoCalendar, audit: &iyakki_tile_api::NoAudit, remote: &iyakki_tile_api::remote::NoRemote, cameras: &iyakki_tile_api::cameras::NoCameras, radio: &iyakki_tile_api::radio::NoRadio };
        let mut old = OldUsage::new();
        let mut g = Gfx::new(w, h);
        g.clear(rgb(9, 11, 20));
        g.clear_hits();
        old.render(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0, &cx, 0);
        g.save_png(&out.join(format!("old-{name}.png"))).unwrap();
    }
}
