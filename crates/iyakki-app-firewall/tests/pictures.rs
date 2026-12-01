//! Pictures of the SDK app and of the older tile with the same facts at the same sizes, for comparing by eye (parity is a person's look, not a pixel
//! match: the SDK app draws with the Look's colours and the skin's tokens, the older tile with its own fixed ones).
//!
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-app-firewall --test pictures -- --ignored` writes `new-<size>.png` and `old-<size>.png`.

use std::cell::RefCell;

use iyakki_app_firewall::{FirewallApp, ID};
use iyakki_tile_firewall as old;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::firewall::{FwFacts, FwOutgoing, FwStatus, MemFirewall};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::R;

const SIZES: [(&str, u32, u32); 4] = [("phone-360x740", 360, 740), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720), ("old-test-1200x654", 1200, 654)];

struct OldPort(RefCell<FwFacts>);

impl old::FirewallPort for OldPort {
    fn facts(&self) -> old::FwFacts {
        let f = self.0.borrow();
        old::FwFacts {
            status: old::FwStatus::Off,
            open_rules: f.open_rules,
            outgoing: f.outgoing.as_ref().map(|o| old::FwOutgoing { block_by_default: o.block_by_default, rules: o.rules, forwards: o.forwards, port_forwards: o.port_forwards }),
            last_error: f.last_error.clone(),
            warnings: f.warnings.clone(),
            blocked_recent: f.blocked_recent,
        }
    }
    fn audit(&self, _: &str, _: &str) {}
}

fn busy() -> FwFacts {
    FwFacts {
        status: FwStatus::Off,
        open_rules: 2,
        outgoing: Some(FwOutgoing { block_by_default: true, rules: 3, forwards: 1, port_forwards: 2 }),
        last_error: Some("table busy".into()),
        warnings: vec!["Port 22 is open to every network.".into(), "A rule names a host that does not resolve.".into()],
        blocked_recent: 7,
    }
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h) in SIZES {
        let mem = MemFirewall::new(busy());
        let mut host = Host::new(FirewallApp::new(Box::new(mem)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        let mut g = Gfx::new(w, h);
        host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
        g.save_png(&out.join(format!("new-{name}.png"))).unwrap();

        let port = OldPort(RefCell::new(busy()));
        let mut tile = old::FirewallTile::new(&port, "amy");
        let mut g = Gfx::new(w, h);
        g.clear(rgb(9, 11, 20));
        g.clear_hits();
        tile.render(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0);
        g.save_png(&out.join(format!("old-{name}.png"))).unwrap();
    }
    // the new one at the largest text size on a phone, where it scrolls
    let mut host = Host::new(FirewallApp::new(Box::new(MemFirewall::new(busy()))), Look::default(), Arrangement::single(360, 740), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.text_scale = 3.0;
    let mut g = Gfx::new(360, 740);
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, 360.0, 740.0), 1.0));
    g.save_png(&out.join("new-phone-text3x.png")).unwrap();
}
