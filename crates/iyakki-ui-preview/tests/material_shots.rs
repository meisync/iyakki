//! The Material flavours on the screen path (F-SDK-817, KI-1294): the Appearance form of Settings drawn on the pixel canvas with the theme set the way the
//! shell sets it, checked for pixels that are the flavour's own colours, and (`IYAKKI_SHOTS=folder`, `--ignored`) a picture per flavour of Settings and Radio.

use iyakki_app_radio::RadioApp;
use iyakki_app_settings_look::ports::MemAppearance;
use iyakki_app_settings_look::AppearancePanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::radio::{MemRadio, RadioState};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::skins::{self, MATERIAL_FLAVOURS};
use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::R;

struct PanelApp(Box<dyn SettingsPanel>);

impl UiApp for PanelApp {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        self.0.view(c, cx)
    }
}

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

fn settings(look: Look, w: u32, h: u32) -> Host<PanelApp> {
    let mut host = Host::new(PanelApp(Box::new(AppearancePanel::new(Box::new(MemAppearance::new())))), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    host.event(&UiEvent::Tick);
    host
}

fn radio(look: Look, w: u32, h: u32) -> Host<RadioApp> {
    let mem = MemRadio::demo();
    mem.set_state(RadioState::Playing { station: "Jazz FM".into(), title: "Evening raga".into(), kbps: 128 });
    mem.set_active(true);
    let mut host = Host::new(RadioApp::new(Box::new(mem)), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&["radio"])), Box::new(MemWallpaper::default()));
    host.event(&UiEvent::Tick);
    host
}

/// The theme in force the way the shell sets it for a chosen Look (a custom theme the toolkit maps the colours of old drawing code by).
fn as_the_shell(look: &Look, key: &str) {
    let leaked = iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: key.to_string(), theme: look.theme }).expect("a theme slot is free");
    iyakki_uikit::theme::set_custom(Some(leaked));
}

#[test]
fn the_appearance_form_reaches_the_screen_in_the_flavours_own_colours() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        as_the_shell(&look, key);
        let (w, h) = (1280u32, 900u32);
        let mut hst = settings(look.clone(), w, h);
        let mut g = Gfx::new(w, h);
        iyakki_uikit::theme::with_raw(|| g.clear(rgb(look.theme.bg_top[0], look.theme.bg_top[1], look.theme.bg_top[2])));
        hst.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
        iyakki_uikit::theme::set_custom(None);
        // a light flavour has no dark block and a dark flavour no bright one (the mapping painted a pale card in the deep ink of its hue)
        let dark = look.theme.bg_top.iter().map(|v| u32::from(*v)).sum::<u32>() < 384;
        let (mut off, mut total) = (0usize, 0usize);
        for p in g.rgba().chunks(4) {
            total += 1;
            let l = (u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) / 3;
            if (!dark && l < 120) || (dark && l > 150) {
                off += 1;
            }
        }
        assert!(off * 10 < total, "{key}: {off} of {total} pixels are on the wrong side of the surface lightness");
    }
}

#[test]
#[ignore]
fn write_the_pictures() {
    let Ok(out) = std::env::var("IYAKKI_SHOTS") else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        as_the_shell(&look, key);
        let (w, h) = (1280u32, 800u32);
        let area = R::new(0.0, 0.0, w as f32, h as f32);
        let ground = rgb(look.theme.bg_top[0], look.theme.bg_top[1], look.theme.bg_top[2]);
        let mut g = Gfx::new(w, h);
        iyakki_uikit::theme::with_raw(|| g.clear(ground));
        settings(look.clone(), w, h).draw(&mut RasterCanvas::new(&mut g, area, 1.0));
        g.save_png(&out.join(format!("material-{}-settings.png", key.trim_start_matches("material-")))).unwrap();
        let mut g = Gfx::new(w, h);
        iyakki_uikit::theme::with_raw(|| g.clear(ground));
        radio(look.clone(), w, h).draw(&mut RasterCanvas::new(&mut g, area, 1.0));
        g.save_png(&out.join(format!("material-{}-radio.png", key.trim_start_matches("material-")))).unwrap();
        iyakki_uikit::theme::set_custom(None);
    }
}
