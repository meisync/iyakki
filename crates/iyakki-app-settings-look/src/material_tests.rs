//! The Appearance page (a Settings form: choice rows, a switch, the list of Looks) in the four Material flavours (F-SDK-817, KI-1294): a golden display
//! list per flavour (read the difference, then `IYAKKI_BLESS=1`) and every text at WCAG AA on the ground it is drawn on. The pixels and the pictures of
//! the page are in `crates/iyakki-ui-preview/tests/material_shots.rs` (this crate may not depend on the toolkit).

use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::skins::{self, MATERIAL_FLAVOURS};

use super::ports::MemAppearance;
use super::AppearancePanel;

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

fn host(look: Look, w: u32, h: u32) -> Host<PanelApp> {
    let mut host = Host::new(PanelApp(Box::new(AppearancePanel::new(Box::new(MemAppearance::new())))), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    host.event(&UiEvent::Tick);
    host
}

fn golden(name: &str, text: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/material").join(name);
    match std::fs::read_to_string(&path) {
        Ok(old) if std::env::var("IYAKKI_BLESS").is_err() => assert_eq!(old, text, "{name} changed: read the difference, then IYAKKI_BLESS=1 to keep it"),
        _ => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).expect("the golden file is written");
            eprintln!("golden written: {name}");
        }
    }
}

#[test]
fn golden_display_lists_of_the_appearance_form_in_the_four_material_flavours() {
    for key in MATERIAL_FLAVOURS {
        golden(&format!("appearance-{key}-1280x900.txt"), &host(flavour(key), 1280, 900).record().to_text());
        golden(&format!("appearance-{key}-360x740.txt"), &host(flavour(key), 360, 740).record().to_text());
    }
}

#[test]
fn every_text_of_the_appearance_form_reads_at_aa_on_the_ground_it_is_drawn_on_in_every_flavour() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        for (w, h) in [(1280, 900), (800, 480), (360, 740)] {
            let bad = host(look.clone(), w, h).record().text_contrast_problems(look.theme.bg_top);
            assert!(bad.is_empty(), "{key} {w}x{h}: {bad:#?}");
        }
    }
}
