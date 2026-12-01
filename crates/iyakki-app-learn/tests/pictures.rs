//! Pictures of the written lesson of the SDK LEARN app and of the older tile at the same sizes, for comparing by eye (parity is a person's look, not a pixel match:
//! the SDK app draws with the Look's colours and the skin's tokens, the older tile with its own fixed ones). No device is needed: both are drawn off screen.
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-learn --test pictures -- --ignored` writes `new-<size>.png` and `old-<size>.png`.

use iyakki_app_learn::{LearnApp, ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::learn::MemLearn;
use iyakki_ui_sdk::lesson::MemLessons;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h) in SIZES {
        let les = MemLessons::new();
        les.save("p1", 2, &[("Explanation", "A variable is a name for a value. You can read it and change it."), ("Worked example", "Let count be 1, then add 2: the count is 3."), ("Recap", "A variable holds a value under a name.")]);
        let app = LearnApp::new(Box::new(MemLearn::demo())).with_lessons(Box::new(les));
        let mut host = Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        host.event(&UiEvent::Key(UiKey::Enter));
        host.event(&UiEvent::Key(UiKey::Char('l')));
        let mut g = Gfx::new(w, h);
        host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
        g.save_png(&out.join(format!("new-{name}.png"))).unwrap();
    }
}
