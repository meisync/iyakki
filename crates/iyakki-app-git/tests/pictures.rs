//! Pictures of the SDK app in the classic Look and in Material gold, for looking at by eye (a person's check, not a pixel match).
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-git --test pictures -- --ignored` writes `<look>-<screen>-<size>.png`.

use iyakki_app_git::{GitApp, ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::git::MemGit;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

fn shot(host: &mut Host<GitApp>, w: u32, h: u32) -> Gfx {
    let mut g = Gfx::new(w, h);
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
    g
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Some(out) = std::env::var("IYAKKI_SHOTS").ok().or_else(|| std::env::var("CARGO_TARGET_DIR").ok().map(|t| format!("{t}/git-shots"))) else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let gold = iyakki_ui_sdk::skins::shipped().into_iter().find(|(k, _)| k == "material-gold").unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
    for (look_name, look) in [("classic", Look::default()), ("gold", gold)] {
        for (name, w, h) in SIZES {
            for screen in ["clones", "changes", "history", "diff"] {
                let mut host = Host::new(GitApp::new(Box::new(MemGit::demo())), look.clone(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
                let keys: Vec<UiKey> = match screen {
                    "changes" => vec![UiKey::Down, UiKey::Down, UiKey::Enter],
                    "history" => vec![UiKey::Down, UiKey::Down, UiKey::Enter, UiKey::Right],
                    "diff" => vec![UiKey::Down, UiKey::Down, UiKey::Enter, UiKey::Enter],
                    _ => vec![],
                };
                for k in keys {
                    host.event(&UiEvent::Key(k));
                }
                shot(&mut host, w, h).save_png(&out.join(format!("{look_name}-{screen}-{name}.png"))).unwrap();
            }
        }
    }
}
