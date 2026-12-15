//! Pictures of the SDK app at three sizes, for looking at (the older tile draws a tile-ABI display list that this repository cannot rasterise outside its
//! wasm host, so there is no picture of it beside these; the text of both is compared by `tests/parity.rs`).
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-chat --test pictures -- --ignored` writes `<screen>-<size>.png`. The regular regression guard is the
//! golden display lists in `tests/golden/*.txt` (`src/tests.rs`).

use iyakki_app_chat::{ChatApp, ID};
use iyakki_ui_sdk::assistant::Turn;
use iyakki_ui_sdk::chatdesk::MemChatDesk;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 3] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)];

fn tap(h: &mut Host<ChatApp>, name: &str) {
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control {name}"));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn send(h: &mut Host<ChatApp>, text: &str) {
    h.event(&UiEvent::Text(text.into()));
    h.event(&UiEvent::Key(UiKey::Enter));
}

/// (name, what the person did)
type Screen = (&'static str, fn(&mut Host<ChatApp>, &MemChatDesk));

fn answer(h: &mut Host<ChatApp>, d: &MemChatDesk) {
    d.script(vec![Turn::say("It is noon in Chennai.\nA few clouds, 31 degrees, and a light wind from the sea.")]);
    send(h, "What time is it, and what is the weather like?");
}

fn question(h: &mut Host<ChatApp>, d: &MemChatDesk) {
    d.script(vec![Turn::call("I will take the files away from the message.", "chat_attach_clear", "{}"), Turn::say("Done.")]);
    send(h, "Clean up what I attached");
}

fn tools_and_files(h: &mut Host<ChatApp>, _d: &MemChatDesk) {
    for p in ["/home/admin/report.pdf", "/home/admin/photo.png"] {
        tap(h, "File");
        h.event(&UiEvent::Text(p.into()));
        h.event(&UiEvent::Key(UiKey::Enter));
    }
    tap(h, "Tools: all");
}

fn earlier(h: &mut Host<ChatApp>, d: &MemChatDesk) {
    d.add_run("r1", "completed", "What is the weather in Chennai", &["you: What is the weather in Chennai", "Sunny."]);
    d.add_run("r2", "failed", "Summarise the tax forms", &["you: Summarise the tax forms"]);
    d.add_run("r3", "completed", "Plan the week", &["you: Plan the week", "Monday: rest."]);
    tap(h, "Earlier");
}

const SCREENS: [Screen; 4] = [("answer", answer), ("question", question), ("tools-and-files", tools_and_files), ("earlier", earlier)];

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (screen, setup) in SCREENS {
        for (name, w, h) in SIZES {
            let desk = MemChatDesk::new();
            let mut host = Host::new(ChatApp::new(Box::new(desk.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
            setup(&mut host, &desk);
            host.event(&UiEvent::Tick);
            let mut g = Gfx::new(w, h);
            host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
            g.save_png(&out.join(format!("{screen}-{name}.png"))).unwrap();
        }
    }
}
