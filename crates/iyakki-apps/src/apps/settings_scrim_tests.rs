//! F-SDK-1260 / F-SDK-811 (KI-1490): in the Settings app of the UI split, a dialog opened by a page (Matrix account, change password) dims the WHOLE app:
//! the tree on the left and the title row above the page as much as the page itself. Drawn through the pixel canvas in the Material flavours; PNGs are
//! written when `IYAKKI_SHOTS` names a folder.

use iyakki_app_settings::{Registry, SettingsHostApp};
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::skins::{self, MATERIAL_FLAVOURS};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

/// The Settings app on `page`, with the key `open` pressed (the dialog of that page), or none.
fn shot(look: &Look, w: u32, h: u32, page: &str, open: Option<char>) -> Gfx {
    let leaked = iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: "settings-scrim".into(), theme: look.theme }).expect("a theme slot is free");
    iyakki_uikit::theme::set_custom(Some(leaked));
    let reg = Registry::new().keep_panels_of(&["account", "people"]);
    let app = SettingsHostApp::with_registry(reg).for_person(true, false);
    let mut host = Host::new(app, look.clone(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    host.app.open_item(&format!("tab:{page}"));
    if let Some(k) = open {
        host.event(&UiEvent::Key(UiKey::Char(k)));
    }
    let mut g = Gfx::new(w, h);
    {
        let mut rc = RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0);
        host.draw(&mut rc);
    }
    iyakki_uikit::theme::set_custom(None);
    g
}

fn lum(g: &Gfx, x: u32, y: u32) -> i32 {
    let i = ((y * g.width() + x) * 4) as usize;
    i32::from(g.rgba()[i]) + i32::from(g.rgba()[i + 1]) + i32::from(g.rgba()[i + 2])
}

#[test]
fn a_settings_dialog_dims_the_tree_the_title_row_and_the_corners_in_every_flavour() {
    let (w, h) = (1280u32, 800u32);
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        for (page, k) in [("matrix", 'a'), ("account", 'p')] {
            let bare = shot(&look, w, h, page, None);
            let with = shot(&look, w, h, page, Some(k));
            // the four corners, the tree (left, middle) and the title row of the page (right of the tree, near the top)
            for (x, y) in [(3, 3), (w - 3, 3), (3, h - 3), (w - 3, h - 3), (w / 16, h / 2), (w - 40, 70)] {
                let (a, b) = (lum(&bare, x, y), lum(&with, x, y));
                assert!(b * 10 < a * 9, "{key} {page}: ({x},{y}) is {b} with the dialog and {a} without: the scrim does not reach it");
            }
        }
    }
}

#[test]
fn pictures_of_settings_with_a_form_open_when_asked_for() {
    let Some(dir) = std::env::var("IYAKKI_SHOTS").ok() else { return };
    for key in ["material-light", "material-gold"] {
        let look = flavour(key);
        for (page, k) in [("matrix", 'a'), ("account", 'p')] {
            let g = shot(&look, 2560, 1600, page, Some(k));
            let name = key.trim_start_matches("material-");
            let file = if page == "matrix" { format!("scrim2-{name}.png") } else { format!("scrim2-{name}-account.png") };
            g.save_png(&std::path::Path::new(&dir).join(file)).unwrap();
        }
    }
}
