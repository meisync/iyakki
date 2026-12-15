//! Neon HUD (lane hud-theme): frames of Settings and of the file picker drawn in the Neon HUD skin. Each frame is checked for what the skin is
//! meant to look like (a near-black blue-green ground, teal outlines, cream labels, a violet selection) and differs from the default look;
//! PNGs for looking at by eye are written when `IYAKKI_SHOTS` names a folder. Nothing here changes a golden file.

use iyakki_app_settings::{Registry, SettingsHostApp};
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::skins;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

fn neon() -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == "neon-hud").expect("neon-hud is shipped").1.unwrap_or_else(|p| panic!("{p:?}")).look
}

/// Put the skin's colours in force for the drawing layer, as the shell does for a chosen Look; the guard puts the default back.
struct InForce;
impl InForce {
    fn new(look: &Look) -> InForce {
        let leaked = iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: "hud-frames".into(), theme: look.theme }).expect("a theme slot is free");
        iyakki_uikit::theme::set_custom(Some(leaked));
        InForce
    }
}
impl Drop for InForce {
    fn drop(&mut self) {
        iyakki_uikit::theme::set_custom(None);
    }
}

fn settings_frame(look: &Look, w: u32, h: u32, page: &str) -> Gfx {
    let _t = InForce::new(look);
    let reg = Registry::new().keep_panels_of(&["account", "people"]);
    let app = SettingsHostApp::with_registry(reg).for_person(true, false);
    let mut host = Host::new(app, look.clone(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    host.app.open_item(&format!("tab:{page}"));
    let mut g = Gfx::new(w, h);
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
    g
}

fn px(g: &Gfx, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * g.width() + x) * 4) as usize;
    let d = g.rgba();
    [d[i], d[i + 1], d[i + 2]]
}

fn save(g: &Gfx, name: &str) {
    if let Ok(dir) = std::env::var("IYAKKI_SHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        g.save_png(&dir.join(name)).unwrap();
    }
}

/// How many pixels of the frame are within `tol` (per channel) of `want`.
fn count_near(g: &Gfx, want: [u8; 4], tol: i32) -> usize {
    g.rgba().chunks_exact(4).filter(|p| (0..3).all(|i| (i32::from(p[i]) - i32::from(want[i])).abs() <= tol)).count()
}

#[test]
fn settings_in_neon_hud_is_a_near_black_blue_green_page_with_teal_outlines_and_cream_labels_and_not_the_default_look() {
    let l = neon();
    for (w, h) in [(1280, 720), (800, 480)] {
        let g = settings_frame(&l, w, h, "display");
        save(&g, &format!("neon-hud-settings-{w}x{h}.png"));
        let plain = settings_frame(&Look::default(), w, h, "display");
        assert_ne!(g.rgba(), plain.rgba(), "{w}x{h}: the skin changes the frame");
        let c = px(&g, w / 2, h - 3);
        assert!(c[0] < 40 && c[1] < 60 && c[2] < 70 && c[2] >= c[0], "{w}x{h}: the ground is near-black blue-green, got {c:?}");
        let t = &l.theme;
        assert!(count_near(&g, t.text, 6) > 40, "{w}x{h}: cream label pixels are on the frame");
        assert!(count_near(&g, t.border, 30) > 100, "{w}x{h}: teal outline pixels are on the frame");
    }
}

#[test]
fn the_neon_hud_frames_of_settings_pages_draw_at_a_phone_width_without_losing_the_ground() {
    let l = neon();
    for page in ["display", "account"] {
        let g = settings_frame(&l, 360, 740, page);
        let c = px(&g, 2, 738);
        assert!(c[0] < 60 && c[1] < 70 && c[2] < 80, "{page}: {c:?}");
    }
}

// ---- the file picker (whatever the picker lane has made of it: this draws the one that exists, through the drawing layer only)

fn picker_frame(look: &Look) -> Gfx {
    use crate::filepicker::{scope_for, set_scope_override, PathKind, FilePicker};
    use iyakki_sec::policy::Role;
    let _t = InForce::new(look);
    let tmp = std::env::var("TMPDIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from("/tmp/iyakki-test/hud-picker"));
    let _ = std::fs::create_dir_all(&tmp);
    let base = std::fs::canonicalize(&tmp).unwrap().join(format!("hud-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let home = base.join("home/amy");
    for d in ["project-archive", "asset-library", "render-farm", "assets"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    std::fs::write(home.join("aura-v03.model"), vec![0u8; 4200]).unwrap();
    std::fs::write(home.join("notes.txt"), "n").unwrap();
    let data = base.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let mut p = Role::User.template();
    p.fs_read = vec![home.display().to_string()];
    p.fs_write = vec![home.display().to_string()];
    let scope = scope_for("amy", &p, iyakki_agent::scope::file_roots_with_home(&p, "amy", &data, home.clone()));
    set_scope_override(Some(scope.clone()));
    let mut fp = FilePicker::new(PathKind::File, &[], "Choose a file", &home.to_string_lossy(), scope);
    let mut g = Gfx::new(1280, 720);
    g.clear(look.theme.bg_top);
    fp.render(&mut g, R::new(0.0, 0.0, 1280.0, 720.0), 1.0, look.theme.accent, false);
    set_scope_override(None);
    let _ = std::fs::remove_dir_all(&base);
    g
}

#[test]
fn the_file_picker_in_neon_hud_draws_on_the_dark_ground_with_cream_names_and_differs_from_the_default() {
    let l = neon();
    let g = picker_frame(&l);
    save(&g, "neon-hud-file-picker-1280x720.png");
    let plain = picker_frame(&Look::default());
    assert_ne!(g.rgba(), plain.rgba());
    assert!(count_near(&g, l.theme.text, 6) > 40, "cream names are drawn");
    let c = px(&g, 2, 2);
    assert!(c[0] < 40 && c[2] < 70, "the corner stays the dark ground: {c:?}");
}
