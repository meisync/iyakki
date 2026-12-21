//! Pictures of the SDK VOICE app's four pages (Read aloud, Dictate, the recorder, My IYAKKI) at the three sizes, for comparing by eye with the older tile (F-SDK-3604):
//! parity is a person's look, not a pixel match (the SDK app draws with the Look's colours and the skin's tokens, the older tile with its own fixed ones). No device is
//! needed: the app is drawn off screen over the in-memory ports. The test is ignored and writes nothing unless a folder is given, and no picture is looked at by it.
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-voice --test pictures -- --ignored` writes `new-<page>-<size>.png`.

use iyakki_app_voice::{VoiceApp, ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::dictate::MemDictate;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::mine::MemMine;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::recorder::MemRecorder;
use iyakki_ui_sdk::voice::MemVoice;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

fn app() -> VoiceApp {
    VoiceApp::new(Box::new(MemVoice::demo())).with_dictate(Box::new(MemDictate::new())).with_recorder(Box::new(MemRecorder::new())).with_mine(Box::new(MemMine::new()))
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h) in SIZES {
        for page in ["read", "dictate", "dictate-text", "dictate-text-large", "recorder", "mine"] {
            let mut a = app();
            if page.starts_with("dictate-") {
                a = VoiceApp::new(Box::new(MemVoice::demo())).with_dictate(Box::new(MemDictate::new().with_assist(iyakki_ui_sdk::assist::MemAssist::new())));
            }
            match page {
                "dictate" => a.open_dictate().unwrap(),
                "dictate-text" | "dictate-text-large" => {
                    a.open_dictate().unwrap();
                    let _ = iyakki_ui_sdk::app::UiApp::run_tool(&mut a, "voice_dictate_text_set", "{\"text\":\"Hello, this is a short note I dictated this morning.\"}");
                }
                "recorder" => a.open_recorder().unwrap(),
                "mine" => a.open_mine().unwrap(),
                _ => {}
            }
            let mut host = Host::new(a, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
            if page == "dictate-text-large" {
                host.text_scale = 2.0;
            }
            let mut g = Gfx::new(w, h);
            host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
            g.save_png(&out.join(format!("new-{page}-{name}.png"))).unwrap();
        }
    }
}
