//! Pictures of the SDK app in the classic skin and the four Material flavours (light, dark, green, gold), for looking at by eye.
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-flows --test pictures -- --ignored` writes `<skin>-<screen>-<size>.png`.

use iyakki_app_flows::{FlowsApp, ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::flows::MemFlows;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

fn tap(h: &mut Host<FlowsApp>, name: &str) {
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}"));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn shot(host: &mut Host<FlowsApp>, w: u32, h: u32, path: &std::path::Path) {
    let mut g = Gfx::new(w, h);
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
    g.save_png(path).unwrap();
}

#[test]
#[ignore]
fn write_the_pictures() {
    // the folder of the environment variable, else `shots` next to this crate (running an ignored test is asking for the pictures)
    let out = std::env::var("IYAKKI_SHOTS").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("shots"));
    std::fs::create_dir_all(&out).unwrap();
    let mut skins: Vec<(String, Look)> = vec![("classic".into(), Look::default())];
    for key in MATERIAL_FLAVOURS {
        let look = shipped().into_iter().find(|(k, _)| k == key).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        skins.push((key.to_string(), look));
    }
    for (skin, look) in skins {
        for (name, w, h) in SIZES {
            let mem = MemFlows::demo();
            let mk = || Host::new(FlowsApp::new(Box::new(mem.clone())), look.clone(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
            shot(&mut mk(), w, h, &out.join(format!("{skin}-flows-{name}.png")));
            let mut r = mk();
            tap(&mut r, "Runs");
            shot(&mut r, w, h, &out.join(format!("{skin}-runs-{name}.png")));
            tap(&mut r, "run2 · Morning report");
            tap(&mut r, "Ask before sending");
            shot(&mut r, w, h, &out.join(format!("{skin}-run-failed-{name}.png")));
            r.event(&UiEvent::Key(UiKey::Char('R')));
            shot(&mut r, w, h, &out.join(format!("{skin}-run-ask-{name}.png")));
        }
    }
}
