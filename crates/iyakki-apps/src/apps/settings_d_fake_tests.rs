//! Settings pages of lane ST-D on the lane's fake port (`settings_device_port.rs`): a change saves, is audited, a person who is not an
//! administrator is refused, a refused or failed answer shows, and the page draws at several sizes. Nothing here reads the session, the
//! services or the hardware, and nothing sleeps. One module per page.

use super::*;
use super::super::settings_device_port::*;
use super::super::settings_port::{PagePort, SettingsDataPort};
use iyakki_shared::settings::Settings;

fn app_on(tab: Tab) -> SettingsApp {
    let cx = crate::apps::tests::cx_with_admin_store("dfake");
    SettingsApp::new(&cx).on(tab)
}

fn draw_at(a: &mut SettingsApp, w: u32, h: u32, f: impl FnOnce(&mut SettingsApp, &mut Gfx, R, f32)) -> Gfx {
    let mut g = Gfx::new(w, h);
    g.clear(rgb(0, 0, 0));
    let s = crate::ui::scale_for(w, h);
    f(a, &mut g, R::new(0.0, 46.0 * s, w as f32, h as f32 - 46.0 * s), s);
    g
}

const SIZES: [(u32, u32); 4] = [(640, 480), (1024, 600), (1280, 720), (1920, 1080)];

#[path = "settings_d_fake_tests/displays_tests.rs"]
mod displays;

#[path = "settings_d_fake_tests/system_sounds_tests.rs"]
mod system_sounds;

#[path = "settings_d_fake_tests/views_tests.rs"]
mod views;

#[path = "settings_d_fake_tests/home_layout_tests.rs"]
mod home_layout;

#[path = "settings_d_fake_tests/screen_saver_tests.rs"]
mod screen_saver;

#[path = "settings_d_fake_tests/appearance_tests.rs"]
mod appearance;

#[path = "settings_d_fake_tests/sound_tests.rs"]
mod sound;

#[path = "settings_d_fake_tests/keyboard_tests.rs"]
mod keyboard;

#[path = "settings_d_fake_tests/usbc_tests.rs"]
mod usbc;

#[path = "settings_d_fake_tests/developer_tests.rs"]
mod developer;

#[path = "settings_d_fake_tests/dev_cluster_tests.rs"]
mod dev_cluster;

#[path = "settings_d_fake_tests/git_keys_tests.rs"]
mod git_keys;

#[path = "settings_d_fake_tests/display_page_tests.rs"]
mod display_page;

#[path = "settings_d_fake_tests/bluetooth_page_tests.rs"]
mod bluetooth_page;

#[path = "settings_d_fake_tests/sound_page_tests.rs"]
mod sound_page;
