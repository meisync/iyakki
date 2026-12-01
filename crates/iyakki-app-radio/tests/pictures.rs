//! Pictures of the SDK app and of the older tile with the same data at the same sizes, for comparing by eye (parity is a person's look, not a pixel
//! match: the SDK app draws with the Look's colours and the skin's tokens, the older tile with its own fixed ones).
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-radio --test pictures -- --ignored` writes `new-<screen>-<size>.png` and `old-<screen>-<size>.png`.
//! The regular regression guard is the golden display lists in `tests/golden/*.txt` (`src/tests.rs`).

mod common;
use common::OldOverMem;

use iyakki_app_radio::{RadioApp, ID};
use iyakki_tile_radio::RadioApp as OldRadio;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::radio::{CertProblem, Holder, MemRadio, RadioState};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::{Event, Key, R};

const SIZES: [(&str, u32, u32); 4] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720), ("old-test-1200x654", 1200, 654)];

fn problem() -> CertProblem {
    CertProblem { station: "Jazz FM".into(), url: "https://jazz.example.org/live.mp3".into(), host: "jazz.example.org".into(), port: 443, changed: false, sha256: "ab".repeat(32), subject: "jazz.example.org".into(), issuer: "Some CA".into(), not_after: 4_000_000_000, trustable: true, message: "The certificate is not signed by an authority this computer knows.".into() }
}

/// (name, what the player says, keys to press first)
type Screen = (&'static str, fn(&MemRadio), &'static [&'static str]);

fn playing(m: &MemRadio) {
    m.set_state(RadioState::Playing { station: "Jazz FM".into(), title: "Evening raga".into(), kbps: 128 });
    m.set_active(true);
}

fn idle(_: &MemRadio) {}

fn failed(m: &MemRadio) {
    m.set_state(RadioState::Failed { station: "Jazz FM".into(), why: "certificate".into() });
    m.set_problem(Some(problem()));
}

fn holder(m: &MemRadio) {
    m.set_holder(Some(Holder { says: "TALES is reading".into(), own_key: Some("tales".into()), outside: None }));
}

const SCREENS: [Screen; 6] = [("playing", playing, &[]), ("idle-language", idle, &["right"]), ("certificate-failed", failed, &[]), ("certificate-question", failed, &["t"]), ("speaker-question", holder, &["enter"]), ("filter", playing, &["l", "j", "a"])];

fn press(k: &str) -> (Key, UiKey) {
    match k {
        "right" => (Key::Right, UiKey::Right),
        "enter" => (Key::Enter, UiKey::Enter),
        c => {
            let ch = c.chars().next().unwrap();
            (Key::Char(ch), UiKey::Char(ch))
        }
    }
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (screen, setup, keys) in SCREENS {
        for (name, w, h) in SIZES {
            let mem = MemRadio::demo();
            setup(&mem);
            let mut host = Host::new(RadioApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
            host.event(&UiEvent::Tick);
            for k in keys {
                host.event(&UiEvent::Key(press(k).1));
            }
            host.event(&UiEvent::Tick);
            let mut g = Gfx::new(w, h);
            host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
            g.save_png(&out.join(format!("new-{screen}-{name}.png"))).unwrap();

            // the older tile over a player of its own with the same data
            let mem = MemRadio::demo();
            setup(&mem);
            let port = OldOverMem::new(&mem);
            let mut old = OldRadio::new(&port);
            for k in keys {
                old.handle_with(&Event::Key(press(k).0), &port);
            }
            let mut g = Gfx::new(w, h);
            g.clear(rgb(9, 11, 20));
            g.clear_hits();
            old.render_with(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0, &port, 0);
            g.save_png(&out.join(format!("old-{screen}-{name}.png"))).unwrap();
        }
    }
}
