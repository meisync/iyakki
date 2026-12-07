//! Pictures of the SDK app for looking at by eye, in the classic look and in the Material skins.
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-store --test pictures -- --ignored` writes `<look>-<screen>-<size>.png`.
//! The regular regression guard is the golden display lists in `tests/golden/*.txt` (`src/tests.rs`).

use iyakki_app_store::{StoreApp, ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::skins::shipped;
use iyakki_ui_sdk::store::MemStore;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

/// (name, keys to press first)
const SCREENS: [(&str, &str); 4] = [("browse", ""), ("detail", "Folder tidy\n"), ("review", "Folder tidy\ni"), ("remove", "Meeting notes\nr")];

fn press(c: char) -> UiEvent {
    UiEvent::Key(if c == '\n' { UiKey::Enter } else { UiKey::Char(c) })
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let mut looks: Vec<(String, Look)> = vec![("classic".into(), Look::default())];
    for key in ["material-light", "material-dark", "material-gold"] {
        if let Some((_, Ok(s))) = shipped().into_iter().find(|(k, _)| k == key) {
            looks.push((key.into(), s.look));
        }
    }
    for (look_name, look) in looks {
        for (screen, keys) in SCREENS {
            for (name, w, h) in SIZES {
                let mem = MemStore::demo();
                let mut host = Host::new(StoreApp::new(Box::new(mem)), look.clone(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
                host.event(&UiEvent::Tick);
                for c in keys.chars() {
                    host.event(&press(c));
                }
                host.event(&UiEvent::Tick);
                let mut g = Gfx::new(w, h);
                host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
                g.save_png(&out.join(format!("{look_name}-{screen}-{name}.png"))).unwrap();
            }
        }
    }
}
